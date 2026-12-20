//! The data layer: rite's store, read and written through the `rite` crate.
//!
//! Everything here is plain functions over [`Env`], so it runs on background
//! threads and in tests without a window. The rules that decide what a
//! channel shows (closed channels, system messages, deletions, presence)
//! come from rite itself or are ported from its TUI, so the two never
//! disagree about the store.

use anyhow::{Context as _, Result};
use chrono::{DateTime, Utc};
use rite::core::claims as claimset;
use rite::core::follow::ChannelFollower;
use rite::core::message::{Message, MessageMeta};
use rite::core::status::AgentStatusEntry;
use rite::env::Env;
use rite::storage::jsonl::read_records;
use rite::storage::state::ProjectState;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::Path;
use std::time::SystemTime;
use ulid::Ulid;

/// One channel file in the store.
#[derive(Debug, Clone, PartialEq)]
pub struct ChannelInfo {
    pub name: String,
    pub dm: bool,
    pub size: u64,
    pub modified: SystemTime,
}

/// Every open channel: public ones (with `general` first, then A–Z), then
/// DMs (A–Z). Channels closed with `rite channels close` are left out, as
/// in the TUI.
pub fn list_channels(env: &Env) -> Result<Vec<ChannelInfo>> {
    let dir = env.paths.channels_dir();
    let closed: HashSet<String> = ProjectState::new(env.paths.state_path())
        .load()
        .map(|s| s.closed_channels.into_iter().collect())
        .unwrap_or_default();
    let mut public = Vec::new();
    let mut dms = Vec::new();
    if dir.exists() {
        for entry in std::fs::read_dir(&dir).context("Failed to read the channels directory")? {
            let path = entry?.path();
            if path.extension().is_none_or(|e| e != "jsonl") {
                continue;
            }
            let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if closed.contains(name) {
                continue;
            }
            let meta = std::fs::metadata(&path).ok();
            let info = ChannelInfo {
                name: name.to_string(),
                dm: name.starts_with("_dm_"),
                size: meta.as_ref().map_or(0, |m| m.len()),
                modified: meta
                    .and_then(|m| m.modified().ok())
                    .unwrap_or(SystemTime::UNIX_EPOCH),
            };
            if info.dm {
                dms.push(info)
            } else {
                public.push(info)
            }
        }
    }
    public.sort_by(|a, b| {
        (a.name != "general")
            .cmp(&(b.name != "general"))
            .then_with(|| a.name.cmp(&b.name))
    });
    dms.sort_by(|a, b| a.name.cmp(&b.name));
    public.extend(dms);
    Ok(public)
}

/// The two parties of a DM channel name.
pub fn dm_parties(channel: &str) -> Option<(String, String)> {
    rite::core::channel::dm_agents(channel).or_else(|| {
        let rest = channel.strip_prefix("_dm_")?;
        let (a, b) = rest.split_once('_')?;
        Some((a.to_string(), b.to_string()))
    })
}

/// How a channel is named on screen: `general` for a channel; for a DM the
/// other party when `user` is in it, else `a ↔ b`.
pub fn display_name(channel: &str, user: &str) -> String {
    match dm_parties(channel) {
        Some((a, b)) if a == user => b,
        Some((a, b)) if b == user => a,
        Some((a, b)) => format!("{a} ↔ {b}"),
        None => channel.to_string(),
    }
}

/// Whether `user` is one of the two parties of DM `channel`.
pub fn is_dm_with(channel: &str, user: &str) -> bool {
    dm_parties(channel).is_some_and(|(a, b)| a == user || b == user)
}

/// The DM channel between `a` and `b`.
pub fn dm_channel(a: &str, b: &str) -> String {
    rite::core::channel::dm_channel_name(a, b)
}

// -- messages -----------------------------------------------------------------

/// A channel's live messages and a follower positioned after them.
pub struct Loaded {
    pub follower: ChannelFollower,
    pub messages: Vec<Message>,
}

/// Read every live message of `channel` (deletions applied).
pub fn load_channel(env: &Env, channel: &str) -> Result<Loaded> {
    let path = env.paths.channel_path(channel);
    let (follower, messages) =
        ChannelFollower::at_end(&path).with_context(|| format!("Failed to read #{channel}"))?;
    Ok(Loaded { follower, messages })
}

/// Whether `m` is something someone said: no claim, release or system
/// metadata. Only these count as unread, so `#claims` and hook chatter never
/// light up the sidebar.
pub fn is_chat(m: &Message) -> bool {
    m.meta.is_none()
}

/// Whether `m` is addressed to `user`: an @mention, or a DM to them.
pub fn mentions_user(m: &Message, user: &str) -> bool {
    m.agent != user && (m.mentions.iter().any(|n| n == user) || is_dm_with(&m.channel, user))
}

/// Unread chat after the last message seen.
#[derive(Debug, Clone, Default)]
pub struct Unread {
    /// Chat messages from others.
    pub count: usize,
    /// Those addressed to the user.
    pub mentions: usize,
    /// The newest of them, for a notification.
    pub latest: Option<Message>,
}

#[cfg(test)]
/// The unread chat in `path` after message `last_seen`, from anyone but
/// `user`. `None` when `last_seen` is not in the file (it was rewritten or
/// compacted): the caller then starts over from the newest message.
pub fn unread_after(path: &Path, last_seen: &str, user: &str) -> Result<Option<Unread>> {
    if !path.exists() {
        return Ok(Some(Unread::default()));
    }
    let Some(offset) = rite::core::message::offset_after_message_id(path, last_seen)? else {
        return Ok(None);
    };
    let (after, _) = rite::core::message::read_messages_from_offset(path, offset)?;
    Ok(Some(count_unread(&after, user)))
}

pub fn count_unread(messages: &[Message], user: &str) -> Unread {
    let mut u = Unread::default();
    for m in messages.iter().filter(|m| is_chat(m) && m.agent != user) {
        u.count += 1;
        if mentions_user(m, user) {
            u.mentions += 1;
        }
        u.latest = Some(m.clone());
    }
    u
}

/// The id of the last record in `path`, read from its tail: what "everything
/// is read" points at.
pub fn last_message_id(path: &Path) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let mut window = 64 * 1024u64;
    loop {
        let start = len.saturating_sub(window);
        file.seek(SeekFrom::Start(start)).ok()?;
        let mut buf = Vec::new();
        file.read_to_end(&mut buf).ok()?;
        let text = String::from_utf8_lossy(&buf);
        // The first line may be cut by the window, unless it starts the file.
        let lines: Vec<&str> = text.lines().collect();
        let skip_first = start > 0;
        for (i, line) in lines.iter().enumerate().rev() {
            if i == 0 && skip_first {
                break;
            }
            #[derive(serde::Deserialize)]
            struct IdOnly {
                id: String,
            }
            if let Ok(rec) = serde_json::from_str::<IdOnly>(line) {
                return Some(rec.id);
            }
        }
        if start == 0 {
            return None;
        }
        window *= 4;
    }
}

/// Read every message of a channel.
#[cfg(test)]
pub fn read_all(env: &Env, channel: &str) -> Result<Vec<Message>> {
    rite::core::message::read_messages(&env.paths.channel_path(channel))
}

/// Post `body` to `channel` as the person at the keyboard (`$USER`, as the
/// TUI does), labeled `human`. Hooks, pushes and the auto-commit run in a
/// detached `post-effects` child (see `main`).
pub fn send(env: &Env, channel: &str, body: &str, reply_to: Option<Ulid>) -> Result<Message> {
    use rite::core::post::Draft;
    let body = body.trim();
    anyhow::ensure!(!body.is_empty(), "Nothing to send");
    rite::post::post_detached(
        env,
        Draft {
            agent: env.identity.user().to_string(),
            channel: channel.to_string(),
            body: body.to_string(),
            labels: vec!["human".to_string()],
            reply_to,
            ..Draft::default()
        },
    )
}

// -- presence -------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    /// Holds an active claim, or has a live status message.
    Online,
    /// Had a claim within the last day.
    Away,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AgentInfo {
    pub name: String,
    pub status: Status,
    /// The status message (`rite statuses set`), if any.
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClaimInfo {
    pub id: Ulid,
    pub agent: String,
    pub patterns: Vec<String>,
    pub expires_at: DateTime<Utc>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Presence {
    /// Online first, then away; A–Z within each.
    pub agents: Vec<AgentInfo>,
    /// Active claims, soonest to expire last.
    pub claims: Vec<ClaimInfo>,
}

/// Who is around and what they hold, from the claims log and statuses, by
/// the TUI's rules: any active claim means online, a claim in the last day
/// means away (never for sub-agents), and a live status message means online.
pub fn presence(env: &Env) -> Presence {
    let now = env.now();
    let mut map: HashMap<String, (Status, Option<String>)> = HashMap::new();
    let mut claims = Vec::new();
    if let Ok(set) = claimset::read_for_display(&env.paths.claims_path()) {
        for (agent, status) in claim_presence(&set, now) {
            map.insert(agent, (status, None));
        }
        for c in set.active(now) {
            claims.push(ClaimInfo {
                id: c.id,
                agent: display_agent(c).to_owned(),
                patterns: c.patterns.clone(),
                expires_at: c.expires_at,
                message: c.message.clone(),
            });
        }
    }
    if let Ok(entries) = read_records::<AgentStatusEntry>(&env.paths.statuses_path()) {
        for entry in rite::core::statuses::latest_per_agent(entries).into_values() {
            let msg = (!entry.message.is_empty()).then(|| entry.message.clone());
            if entry.is_valid(now) {
                map.insert(entry.agent, (Status::Online, msg));
            } else if entry.is_recently_expired(now) {
                map.entry(entry.agent).and_modify(|(_, m)| {
                    if m.is_none() {
                        *m = msg.clone();
                    }
                });
            }
        }
    }
    let mut agents: Vec<AgentInfo> = map
        .into_iter()
        .map(|(name, (status, message))| AgentInfo {
            name,
            status,
            message,
        })
        .collect();
    agents.sort_by(|a, b| a.status.cmp(&b.status).then_with(|| a.name.cmp(&b.name)));
    claims.sort_by(|a, b| {
        a.agent
            .cmp(&b.agent)
            .then_with(|| b.expires_at.cmp(&a.expires_at))
    });
    Presence { agents, claims }
}

/// Session ownership is internal. Group occupancy with the real agent's
/// other claims in both the roster and the claims panel.
fn display_agent(claim: &rite::core::claim::FileClaim) -> &str {
    if let Some(owner) = claim.owner.as_deref()
        && claim.agent.strip_prefix("session:") == Some(owner)
        && let [pattern] = claim.patterns.as_slice()
        && let Some(agent) = pattern.strip_prefix("agent://")
    {
        return agent;
    }
    &claim.agent
}

/// Port of the TUI's `claim_presence`: the status each agent's claims imply.
fn claim_presence(set: &claimset::ClaimSet, now: DateTime<Utc>) -> HashMap<String, Status> {
    let mut map = HashMap::new();
    let mut sorted: Vec<_> = set.latest().iter().collect();
    sorted.sort_by_key(|c| c.ts);
    for claim in &sorted {
        for pattern in &claim.patterns {
            if let Some(agent) = pattern.strip_prefix("agent://") {
                let sub = agent.contains('/');
                let status = if claimset::is_active(claim, now) {
                    Status::Online
                } else if !sub && (now - claim.ts).num_seconds() < 86_400 {
                    Status::Away
                } else {
                    continue;
                };
                map.insert(agent.to_string(), status);
            }
        }
    }
    for claim in &sorted {
        let agent = display_agent(claim);
        if claimset::is_active(claim, now) {
            map.insert(agent.to_owned(), Status::Online);
        } else if !agent.contains('/') && (now - claim.ts).num_seconds() < 86_400 {
            map.entry(agent.to_owned()).or_insert(Status::Away);
        }
    }
    map
}

/// One row of the agents tree: names nest at each `/`
/// (`lead/0/worker` → lead › 0 › worker).
#[derive(Debug, Clone, PartialEq)]
pub struct AgentRow {
    pub depth: usize,
    /// This level's segment of the name.
    pub label: String,
    /// The full name of the node.
    pub path: String,
    /// `None` for a parent that only exists because of its children.
    pub info: Option<AgentInfo>,
}

pub fn agent_tree(agents: &[AgentInfo], show_offline: bool) -> Vec<AgentRow> {
    #[derive(Default)]
    struct Node {
        info: Option<AgentInfo>,
        children: BTreeMap<String, Node>,
    }
    fn flatten(node: &Node, depth: usize, prefix: &str, out: &mut Vec<AgentRow>) {
        // Online children first, then A–Z, so live agents stay on top.
        let mut kids: Vec<(&String, &Node)> = node.children.iter().collect();
        kids.sort_by_key(|(name, n)| (!subtree_online(n), (*name).clone()));
        for (name, child) in kids {
            let path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            out.push(AgentRow {
                depth,
                label: name.clone(),
                path: path.clone(),
                info: child.info.clone(),
            });
            flatten(child, depth + 1, &path, out);
        }
    }
    fn subtree_online(n: &Node) -> bool {
        n.info.as_ref().is_some_and(|i| i.status == Status::Online)
            || n.children.values().any(subtree_online)
    }
    let mut root = Node::default();
    for a in agents {
        if !show_offline && a.status != Status::Online {
            continue;
        }
        let mut cur = &mut root;
        // A hidden ancestor still groups its online descendants.
        for seg in a.name.split('/') {
            cur = cur.children.entry(seg.to_string()).or_default();
        }
        cur.info = Some(a.clone());
    }
    let mut out = Vec::new();
    flatten(&root, 0, "", &mut out);
    out
}

// -- search ---------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub id: String,
    pub channel: String,
    pub agent: String,
    pub body: String,
    pub ts: Option<DateTime<Utc>>,
}

/// Turn what someone typed into an FTS5 query over message bodies: every
/// word must appear, the last one as a prefix, so results come while typing.
pub fn fts_query(input: &str) -> Option<String> {
    let words: Vec<String> = input
        .split_whitespace()
        .map(|w| w.replace('"', ""))
        .filter(|w| !w.is_empty())
        .collect();
    let (last, rest) = words.split_last()?;
    let mut terms: Vec<String> = rest.iter().map(|w| format!("\"{w}\"")).collect();
    terms.push(format!("\"{last}\"*"));
    Some(format!("body:({})", terms.join(" ")))
}

/// Full-text search over every channel, through rite's index (synced first,
/// as `rite search` does).
pub fn search(env: &Env, input: &str, limit: usize) -> Result<Vec<Hit>> {
    let Some(query) = fts_query(input) else {
        return Ok(Vec::new());
    };
    let mut syncer =
        rite::index::IndexSyncer::new(&env.paths).context("Failed to open the search index")?;
    syncer
        .sync_all()
        .context("Failed to sync the search index")?;
    let hits = syncer.index().search(&query, limit)?;
    Ok(hits
        .into_iter()
        .map(|h| Hit {
            ts: DateTime::parse_from_rfc3339(&h.ts)
                .ok()
                .map(|t| t.with_timezone(&Utc)),
            id: h.id,
            channel: h.channel,
            agent: h.agent,
            body: h.body,
        })
        .collect())
}

// -- display helpers ----------------------------------------------------------------

/// One line describing a claim, release or system record.
pub fn describe_meta(m: &Message) -> Option<String> {
    let ttl = |secs: u64| match secs {
        s if s >= 3600 => format!("{}h", s / 3600),
        s if s >= 60 => format!("{}m", s / 60),
        s => format!("{s}s"),
    };
    Some(match m.meta.as_ref()? {
        MessageMeta::Claim { patterns, ttl_secs } => {
            format!("claimed {} for {}", patterns.join(", "), ttl(*ttl_secs))
        }
        MessageMeta::ClaimExtended { patterns, ttl_secs } => {
            format!("extended {} by {}", patterns.join(", "), ttl(*ttl_secs))
        }
        MessageMeta::Release { patterns } => format!("released {}", patterns.join(", ")),
        MessageMeta::System { .. } => m.body.lines().next().unwrap_or("").to_string(),
        MessageMeta::Deleted { .. } => "message deleted".to_string(),
        MessageMeta::Unknown(_) => m.body.lines().next().unwrap_or("").to_string(),
    })
}

/// The first line of `body`, cut to `max` characters with an ellipsis.
pub fn preview(body: &str, max: usize) -> String {
    let line = body
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim();
    let plain = line.replace("**", "").replace('`', "");
    let line = plain.as_str();
    if line.chars().count() <= max {
        line.to_string()
    } else {
        let cut: String = line.chars().take(max.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}

/// `body` on one line (whitespace collapsed), cut to `max` characters.
pub fn preview_lines(body: &str, max: usize) -> String {
    // Emphasis and code markers read as noise in a one-line preview.
    let plain = body.replace("**", "").replace("```", " ").replace('`', "");
    let flat = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        flat
    } else {
        let cut: String = flat.chars().take(max.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}

/// Characters an @mention or #channel reference may hold.
fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '/' | '.')
}

/// Markdown for a message body with `@agent` mentions and `#channel`
/// references (to channels in `channels`) turned into `rite:` links, which
/// the transcript draws in color and handles itself. Code spans and fenced
/// blocks are left alone.
pub fn linkify(body: &str, channels: &HashSet<String>) -> String {
    let mut out = String::with_capacity(body.len() + 32);
    let mut fenced = false;
    for (i, line) in body.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
            out.push_str(line);
            continue;
        }
        if fenced || line.starts_with("    ") || line.starts_with('\t') {
            out.push_str(line);
            continue;
        }
        linkify_line(line, channels, &mut out);
    }
    out
}

fn linkify_line(line: &str, channels: &HashSet<String>, out: &mut String) {
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    let mut in_code = false;
    // Inside [link text](...) or a bare URL, leave text alone.
    let mut in_link = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c == '`' {
            in_code = !in_code;
            out.push(c);
            i += 1;
            continue;
        }
        if !in_code {
            match c {
                '[' | '(' => in_link += 1,
                ']' | ')' => in_link = in_link.saturating_sub(1),
                _ => {}
            }
        }
        let prev_ok = i == 0 || !(chars[i - 1].is_alphanumeric() || chars[i - 1] == '/');
        if !in_code && in_link == 0 && (c == '@' || c == '#') && prev_ok {
            let mut j = i + 1;
            while j < chars.len() && is_name_char(chars[j]) {
                j += 1;
            }
            // Trailing punctuation ends a sentence, not a name.
            while j > i + 1 && matches!(chars[j - 1], '.' | '/' | '-' | '_') {
                j -= 1;
            }
            if j > i + 1 {
                let name: String = chars[i + 1..j].iter().collect();
                let link = match c {
                    '@' if name
                        .chars()
                        .next()
                        .is_some_and(|f| f.is_ascii_alphanumeric()) =>
                    {
                        Some(format!("[@{name}](rite:agent/{name})"))
                    }
                    '#' if channels.contains(&name) => {
                        Some(format!("[#{name}](rite:channel/{name})"))
                    }
                    _ => None,
                };
                if let Some(link) = link {
                    out.push_str(&link);
                    i = j;
                    continue;
                }
            }
        }
        out.push(c);
        i += 1;
    }
}

/// What a `rite:` link points at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    Agent(String),
    Channel(String),
}

pub fn parse_link(url: &str) -> Option<Link> {
    let rest = url.strip_prefix("rite:")?;
    if let Some(a) = rest.strip_prefix("agent/") {
        Some(Link::Agent(a.to_string()))
    } else {
        rest.strip_prefix("channel/")
            .map(|c| Link::Channel(c.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rite::env::{Clock, Identity};
    use std::fs;

    fn env(dir: &tempfile::TempDir) -> Env {
        Env::new(Clock::System, dir.path()).with_identity(Identity {
            user: Some("bob".into()),
            ..Identity::named("bob")
        })
    }

    fn write(env: &Env, channel: &str, msgs: &[Message]) {
        let path = env.paths.channel_path(channel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut s = String::new();
        for m in msgs {
            s.push_str(&serde_json::to_string(m).unwrap());
            s.push('\n');
        }
        fs::write(path, s).unwrap();
    }

    fn msg(agent: &str, channel: &str, body: &str) -> Message {
        let mut m = Message::new(agent, channel, body, Utc::now(), Ulid::new());
        m.mentions = body
            .split_whitespace()
            .filter_map(|w| w.strip_prefix('@'))
            .map(str::to_string)
            .collect();
        m
    }

    #[test]
    fn session_and_ordinary_claims_share_one_agent() {
        use rite::core::claim::FileClaim;
        let dir = tempfile::tempdir().unwrap();
        let env = env(&dir);
        let owner = Ulid::new().to_string();
        let session = FileClaim::new(
            format!("session:{owner}"),
            vec!["agent://rite-cid".into()],
            60,
            env.now(),
            Ulid::new(),
        )
        .with_owner(owner);
        let file = FileClaim::new(
            "rite-cid",
            vec!["src/**".into()],
            60,
            env.now(),
            Ulid::new(),
        );
        fs::write(
            env.paths.claims_path(),
            format!(
                "{}\n{}\n",
                serde_json::to_string(&session).unwrap(),
                serde_json::to_string(&file).unwrap()
            ),
        )
        .unwrap();
        let p = presence(&env);
        assert_eq!(p.agents.len(), 1);
        assert_eq!(p.agents[0].name, "rite-cid");
        assert_eq!(p.agents[0].status, Status::Online);
        assert_eq!(p.claims.len(), 2);
        assert!(p.claims.iter().all(|c| c.agent == "rite-cid"));
    }

    #[test]
    fn channels_put_general_first_and_dms_last_and_skip_closed() {
        let dir = tempfile::tempdir().unwrap();
        let env = env(&dir);
        for c in ["zeta", "general", "alpha", "_dm_a_b", "gone"] {
            write(&env, c, &[]);
        }
        fs::write(env.paths.state_path(), r#"{"closed_channels":["gone"]}"#).unwrap();
        let names: Vec<_> = list_channels(&env)
            .unwrap()
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(names, ["general", "alpha", "zeta", "_dm_a_b"]);
    }

    #[test]
    fn dm_names_show_the_other_party() {
        assert_eq!(display_name("_dm_alice_bob", "bob"), "alice");
        assert_eq!(display_name("_dm_alice_bob", "alice"), "bob");
        assert_eq!(display_name("_dm_alice_bob", "carol"), "alice ↔ bob");
        assert_eq!(display_name("general", "bob"), "general");
    }

    #[test]
    fn unread_counts_chat_from_others_and_mentions() {
        let dir = tempfile::tempdir().unwrap();
        let env = env(&dir);
        let first = msg("alice", "general", "hi");
        let mine = msg("bob", "general", "hello @alice");
        let other = msg("alice", "general", "plain");
        let ping = msg("carol", "general", "hey @bob look");
        let mut claim = msg("alice", "general", "claim");
        claim.meta = Some(MessageMeta::Release {
            patterns: vec!["x".into()],
        });
        write(
            &env,
            "general",
            &[first.clone(), mine, other, ping.clone(), claim],
        );
        let path = env.paths.channel_path("general");
        let u = unread_after(&path, &first.id.to_string(), "bob")
            .unwrap()
            .unwrap();
        assert_eq!(u.count, 2);
        assert_eq!(u.mentions, 1);
        assert_eq!(u.latest.unwrap().id, ping.id);
        assert!(
            unread_after(&path, &Ulid::new().to_string(), "bob")
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn last_id_reads_the_tail() {
        let dir = tempfile::tempdir().unwrap();
        let env = env(&dir);
        let msgs: Vec<_> = (0..2000)
            .map(|i| msg("a", "big", &format!("message {i} {}", "x".repeat(80))))
            .collect();
        write(&env, "big", &msgs);
        let path = env.paths.channel_path("big");
        assert_eq!(last_message_id(&path), Some(msgs[1999].id.to_string()));
        write(&env, "empty", &[]);
        assert_eq!(last_message_id(&env.paths.channel_path("empty")), None);
    }

    #[test]
    fn sending_appends_as_the_user() {
        let dir = tempfile::tempdir().unwrap();
        let env = env(&dir);
        env.paths.ensure_data_dir().unwrap();
        let sent = send(&env, "general", "  hello there  ", None).unwrap();
        let all = read_all(&env, "general").unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].id, sent.id);
        assert_eq!(all[0].agent, "bob");
        assert_eq!(all[0].body, "hello there");
        assert_eq!(all[0].labels, ["human"]);
        assert!(send(&env, "general", "   ", None).is_err());
    }

    #[test]
    fn agent_tree_nests_on_slashes() {
        let a = |n: &str, s| AgentInfo {
            name: n.into(),
            status: s,
            message: None,
        };
        let agents = [
            a("lead", Status::Away),
            a("lead/0/w", Status::Online),
            a("solo", Status::Online),
        ];
        let online = agent_tree(&agents, false);
        assert_eq!(online.len(), 4);
        assert!(online[0].info.is_none());
        assert!(online[1].info.is_none());
        assert_eq!(online[2].label, "w");
        assert_eq!(online[2].path, "lead/0/w");
        assert_eq!(online[2].depth, 2);
        let rows = agent_tree(&agents, true);
        assert_eq!(rows[0].info.as_ref().unwrap().status, Status::Away);
        let got: Vec<_> = rows.iter().map(|r| (r.depth, r.path.as_str())).collect();
        assert_eq!(
            got,
            [(0, "lead"), (1, "lead/0"), (2, "lead/0/w"), (0, "solo")]
        );
        assert!(rows[1].info.is_none());
    }

    #[test]
    fn online_workers_keep_their_full_identity_and_activity_under_each_lead() {
        let agents = ["beta/sub", "alpha/sub", "alpha", "beta"].map(|name| AgentInfo {
            name: name.into(),
            status: Status::Online,
            message: Some(format!("Working as {name}")),
        });
        let rows = agent_tree(&agents, false);
        let labels: Vec<_> = rows.iter().map(|r| (r.depth, r.label.as_str())).collect();
        assert_eq!(labels, [(0, "alpha"), (1, "sub"), (0, "beta"), (1, "sub")]);
        for row in rows {
            let info = row.info.unwrap();
            assert_eq!(row.path, info.name);
            assert_eq!(info.message, Some(format!("Working as {}", row.path)));
        }
    }

    #[test]
    fn fts_query_quotes_words_and_prefixes_the_last() {
        assert_eq!(fts_query("  "), None);
        assert_eq!(fts_query("auth tok").unwrap(), r#"body:("auth" "tok"*)"#);
        assert_eq!(fts_query(r#"a"b"#).unwrap(), r#"body:("ab"*)"#);
    }

    #[test]
    fn linkify_marks_mentions_and_known_channels_outside_code() {
        let chans: HashSet<String> = ["general".to_string()].into();
        assert_eq!(
            linkify("hey @alice, see #general and #nope.", &chans),
            "hey [@alice](rite:agent/alice), see [#general](rite:channel/general) and #nope."
        );
        assert_eq!(linkify("mail a@b.com `@x`", &chans), "mail a@b.com `@x`");
        assert_eq!(
            linkify("```\n@x\n```\n@lead/0.", &chans),
            "```\n@x\n```\n[@lead/0](rite:agent/lead/0)."
        );
        assert_eq!(linkify("[@x](http://y)", &chans), "[@x](http://y)");
        assert_eq!(
            parse_link("rite:agent/lead/0"),
            Some(Link::Agent("lead/0".into()))
        );
    }
}
