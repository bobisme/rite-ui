//! The main window: channel sidebar, transcript with composer, and the
//! agents / claims / search panel.
//!
//! This module holds state, behavior and key bindings; rendering lives in
//! `sidebar.rs`, `transcript.rs` and `panel.rs`.

mod panel;
mod sidebar;
mod transcript;

use crate::rows::{self, Row};
use crate::settings::{ChannelSort, Notify, Settings};
use crate::store::{self, ChannelInfo, Hit, Presence, Unread};
use crate::theme::{self, Appearance};
use gpui_kit::component::{
    ActiveTheme as _, WindowExt as _, h_flex,
    input::{InputEvent, InputState, TextareaState},
    kbd::Kbd,
    message_scroller::MessageScrollerState,
    notification::Notification,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rite::core::follow::ChannelFollower;
use rite::core::message::Message;
use rite::env::Env;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use ulid::Ulid;

actions!(
    rite_ui,
    [
        NextChannel,
        PrevChannel,
        NextUnread,
        PrevUnread,
        QuickSwitch,
        FocusComposer,
        FocusTranscript,
        FocusSearch,
        FocusFilter,
        ScrollUp,
        ScrollDown,
        PageUp,
        PageDown,
        ScrollTop,
        ScrollBottom,
        ReplyLast,
        CancelReply,
        ToggleSystem,
        TogglePanel,
        ToggleSidebar,
        ShowAgents,
        ShowClaims,
        MarkAllRead,
        ShowHelp,
        ZoomIn,
        ZoomOut,
        ResetZoom,
        Refresh,
        Quit,
    ]
);

pub const TRANSCRIPT_CONTEXT: &str = "RiteTranscript";
pub const COMPOSER_CONTEXT: &str = "RiteComposer";
pub const FIELD_CONTEXT: &str = "RiteField";

/// How often the store is checked for new messages.
const POLL_EVERY: Duration = Duration::from_millis(750);
/// How often presence (claims, statuses) is re-read.
const PRESENCE_EVERY: Duration = Duration::from_secs(3);
/// Presence is re-read at least this often, for claims that expire.
const PRESENCE_MAX_AGE: Duration = Duration::from_secs(30);
/// Messages shown when a channel opens; "Show older" adds this many.
const PAGE: usize = 400;
/// How long a message jumped to stays highlighted.
const FLASH: Duration = Duration::from_millis(1800);
/// Channels without a message in this long count as stale.
const STALE: Duration = Duration::from_secs(30 * 86_400);

/// Hotkeys for the help dialog: (section, [(keys, what)]).
pub const HOTKEYS: &[(&str, &[(&str, &str)])] = &[
    (
        "Channels",
        &[
            ("Alt+↓ / Alt+↑", "Next / previous channel"),
            ("Alt+Shift+↓ / ↑", "Next / previous unread"),
            ("Ctrl+K", "Jump to a channel"),
            ("Ctrl+Shift+A", "Mark everything read"),
            ("Ctrl+B", "Show / hide the sidebar"),
        ],
    ),
    (
        "Messages",
        &[
            ("Enter", "Send"),
            ("Shift+Enter", "New line"),
            ("Esc", "Leave the composer, cancel a reply"),
            ("i / Enter", "Back to the composer"),
            ("j / k", "Scroll down / up"),
            ("d / u, PgDn / PgUp", "Page down / up"),
            ("g / G", "Oldest / newest"),
            ("r", "Reply to the last message"),
            ("Ctrl+H", "Show / hide system messages"),
        ],
    ),
    (
        "Panel and app",
        &[
            ("Ctrl+F or /", "Search messages"),
            ("Ctrl+I", "Show / hide the agents panel"),
            ("a / c", "Agents / claims in the panel"),
            ("Ctrl+= / Ctrl+-", "Zoom in / out"),
            ("Ctrl+0", "Reset zoom"),
            ("Ctrl+R", "Reload"),
            ("?", "This help"),
            ("q / Ctrl+Q", "Quit"),
        ],
    ),
];

/// Cmd on macOS, Ctrl elsewhere.
macro_rules! sec {
    ($k:literal) => {
        if cfg!(target_os = "macos") {
            concat!("cmd-", $k)
        } else {
            concat!("ctrl-", $k)
        }
    };
}

fn zoom(dir: i32, cx: &mut App) {
    let z = theme::step_zoom(dir, cx);
    Settings::update(cx, |s| s.zoom = (z != 1.).then_some(z));
    cx.refresh_windows();
}

pub fn bind_keys(cx: &mut App) {
    cx.on_action(|_: &ZoomIn, cx| zoom(1, cx));
    cx.on_action(|_: &ZoomOut, cx| zoom(-1, cx));
    cx.on_action(|_: &ResetZoom, cx| zoom(0, cx));
    cx.on_action(|_: &Quit, cx| cx.quit());
    let t = Some(TRANSCRIPT_CONTEXT);
    let c = Some(COMPOSER_CONTEXT);
    let f = Some(FIELD_CONTEXT);
    cx.bind_keys([
        // Anywhere.
        KeyBinding::new("alt-down", NextChannel, None),
        KeyBinding::new("alt-up", PrevChannel, None),
        KeyBinding::new("alt-shift-down", NextUnread, None),
        KeyBinding::new("alt-shift-up", PrevUnread, None),
        KeyBinding::new(sec!("k"), QuickSwitch, None),
        KeyBinding::new(sec!("f"), FocusSearch, None),
        KeyBinding::new(sec!("h"), ToggleSystem, None),
        KeyBinding::new(sec!("i"), TogglePanel, None),
        KeyBinding::new(sec!("b"), ToggleSidebar, None),
        KeyBinding::new(sec!("shift-a"), MarkAllRead, None),
        KeyBinding::new(sec!("r"), Refresh, None),
        KeyBinding::new(sec!("q"), Quit, None),
        KeyBinding::new(sec!("="), ZoomIn, None),
        KeyBinding::new(sec!("+"), ZoomIn, None),
        KeyBinding::new(sec!("shift-="), ZoomIn, None),
        KeyBinding::new(sec!("-"), ZoomOut, None),
        KeyBinding::new(sec!("0"), ResetZoom, None),
        // The transcript, when the composer is not focused.
        KeyBinding::new("j", ScrollDown, t),
        KeyBinding::new("down", ScrollDown, t),
        KeyBinding::new("k", ScrollUp, t),
        KeyBinding::new("up", ScrollUp, t),
        KeyBinding::new("d", PageDown, t),
        KeyBinding::new("pagedown", PageDown, t),
        KeyBinding::new("space", PageDown, t),
        KeyBinding::new("u", PageUp, t),
        KeyBinding::new("pageup", PageUp, t),
        KeyBinding::new("g", ScrollTop, t),
        KeyBinding::new("home", ScrollTop, t),
        KeyBinding::new("shift-g", ScrollBottom, t),
        KeyBinding::new("end", ScrollBottom, t),
        KeyBinding::new("i", FocusComposer, t),
        KeyBinding::new("enter", FocusComposer, t),
        KeyBinding::new("r", ReplyLast, t),
        KeyBinding::new("/", FocusSearch, t),
        KeyBinding::new("shift-/", ShowHelp, t),
        KeyBinding::new("a", ShowAgents, t),
        KeyBinding::new("c", ShowClaims, t),
        KeyBinding::new("escape", CancelReply, t),
        KeyBinding::new("q", Quit, t),
        // The composer and the sidebar/search fields.
        KeyBinding::new("escape", FocusTranscript, c),
        KeyBinding::new("escape", FocusTranscript, f),
    ]);
}

/// Command-line choices applied once at startup.
#[derive(Debug, Clone, Default)]
pub struct StartOptions {
    pub channel: Option<String>,
    pub appearance: Appearance,
    /// Debug hook (`RITE_UI_OPEN`): open a dialog or panel at startup for
    /// screenshots: `help`, `switch`, `search:<query>`, `agents`, `claims`.
    pub open: Option<String>,
    /// Don't show desktop notifications (tests, screenshots).
    pub quiet: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelTab {
    Agents,
    Claims,
    Search,
}

/// Unread tracking for one channel, independent of the open transcript.
struct Tracked {
    follower: ChannelFollower,
    unread: Unread,
}

#[derive(Default)]
struct SearchState {
    query: String,
    hits: Vec<Hit>,
    running: bool,
    error: Option<String>,
    generation: u64,
}

pub struct RiteApp {
    env: Env,
    /// Who messages typed here are from: `$USER`, as in the TUI.
    user: String,
    /// Key for this data directory in [`Settings::seen`].
    store_key: String,
    channels: Vec<ChannelInfo>,
    channel_names: HashSet<String>,
    tracked: HashMap<String, Tracked>,
    /// Channels whose unread state is still being read at startup.
    loading_unread: bool,
    current: Option<String>,
    messages: Vec<Message>,
    follower: Option<ChannelFollower>,
    /// First message index the transcript shows.
    start: usize,
    rows: Vec<Row>,
    /// Message index by id, for reply lookups.
    by_id: HashMap<Ulid, usize>,
    /// Indexes of the replies to each message, oldest first.
    replies: HashMap<Ulid, Vec<usize>>,
    /// The first unread message when the channel was opened.
    new_from: Option<Ulid>,
    show_system: bool,
    scroller: Entity<MessageScrollerState>,
    transcript_focus: FocusHandle,
    composer: Entity<TextareaState>,
    reply_to: Option<Message>,
    /// Unsent text per channel, kept while switching.
    drafts: HashMap<String, String>,
    filter_input: Entity<InputState>,
    search_input: Entity<InputState>,
    search: SearchState,
    presence: Presence,
    presence_loading: bool,
    panel_tab: PanelTab,
    show_offline: bool,
    /// The agent picked in the panel (from a mention or the list).
    focused_agent: Option<String>,
    flash: Option<(Ulid, Instant)>,
    window_active: bool,
    quiet: bool,
    sidebar_collapsed_now: bool,
    status: Option<String>,
    _tasks: Vec<Task<()>>,
    _subs: Vec<Subscription>,
}

impl RiteApp {
    pub fn new(env: Env, start: StartOptions, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let user = env.identity.user().to_string();
        let store_key = env.paths.data_dir().display().to_string();
        let scroller = cx.new(|cx| MessageScrollerState::new(0, cx));
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 12)
                .submit_on_enter(true)
                .placeholder("Message")
        });
        let filter_input = cx.new(|cx| InputState::new(window, cx).placeholder("Find a channel"));
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("Search messages"));

        let subs = vec![
            cx.subscribe_in(&composer, window, |_, _, ev: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { shift: false, .. } = ev {
                    // Sending updates the composer, which is mid-update here.
                    cx.defer_in(window, |this, window, cx| this.send(window, cx));
                }
            }),
            cx.subscribe_in(
                &filter_input,
                window,
                |this, input, ev: &InputEvent, window, cx| {
                    match ev {
                        InputEvent::Change => cx.notify(),
                        InputEvent::PressEnter { .. } => {
                            // Open the first match.
                            let q = input.read(cx).value().to_string();
                            if let Some(name) = this.visible_channels(&q, cx).first().cloned() {
                                cx.defer_in(window, move |this, window, cx| {
                                    this.filter_input
                                        .update(cx, |s, cx| s.set_value("", window, cx));
                                    this.open_channel(&name, window, cx);
                                });
                            }
                        }
                        _ => {}
                    }
                },
            ),
            cx.subscribe_in(
                &search_input,
                window,
                |this, input, ev: &InputEvent, _, cx| match ev {
                    InputEvent::Change | InputEvent::PressEnter { .. } => {
                        let q = input.read(cx).value().to_string();
                        this.run_search(q, cx);
                    }
                    _ => {}
                },
            ),
            cx.observe_window_activation(window, |this, window, cx| {
                this.window_active = window.is_window_active();
                if this.window_active {
                    this.mark_current_seen(cx);
                }
            }),
            cx.observe_window_appearance(window, |_, window, cx| {
                theme::system_changed(window, cx);
            }),
        ];

        let settings = Settings::get(cx).clone();
        let mut this = Self {
            env,
            user,
            store_key,
            channels: Vec::new(),
            channel_names: HashSet::new(),
            tracked: HashMap::new(),
            loading_unread: true,
            current: None,
            messages: Vec::new(),
            follower: None,
            start: 0,
            rows: Vec::new(),
            by_id: HashMap::new(),
            replies: HashMap::new(),
            new_from: None,
            show_system: settings.show_system,
            scroller,
            transcript_focus: cx.focus_handle(),
            composer,
            reply_to: None,
            drafts: HashMap::new(),
            filter_input,
            search_input,
            search: SearchState::default(),
            presence: Presence::default(),
            presence_loading: true,
            panel_tab: PanelTab::Agents,
            show_offline: false,
            focused_agent: None,
            flash: None,
            window_active: true,
            quiet: start.quiet,
            sidebar_collapsed_now: false,
            status: None,
            _tasks: Vec::new(),
            _subs: subs,
        };

        this.refresh_channels(cx);
        let first = start
            .channel
            .map(|c| c.trim_start_matches('#').to_string())
            .and_then(|c| this.resolve_channel(&c))
            .or_else(|| settings.channel.filter(|c| this.channel_names.contains(c)))
            .or_else(|| {
                this.channel_names
                    .contains("general")
                    .then(|| "general".into())
            })
            .or_else(|| this.channels.first().map(|c| c.name.clone()));
        if let Some(name) = first {
            this.open_channel(&name, window, cx);
        }
        this.load_unread(cx);
        this.start_poll_loop(cx);
        this.start_presence_loop(cx);
        if let Some(which) = start.open {
            cx.defer_in(window, move |this, window, cx| {
                this.open_debug(&which, window, cx)
            });
        }
        this
    }

    fn open_debug(&mut self, which: &str, window: &mut Window, cx: &mut Context<Self>) {
        match which.split_once(':') {
            Some(("search", q)) => {
                let q = q.to_string();
                self.search_input
                    .update(cx, |s, cx| s.set_value(q.clone(), window, cx));
                self.show_panel(PanelTab::Search, cx);
                self.run_search(q, cx);
            }
            Some(("agent", a)) => self.focus_agent(a.to_string(), cx),
            _ => match which {
                "help" => self.open_help(window, cx),
                "switch" => self.open_switcher(window, cx),
                "agents" => self.show_panel(PanelTab::Agents, cx),
                "claims" => self.show_panel(PanelTab::Claims, cx),
                other => tracing::warn!("unknown RITE_UI_OPEN value {other}"),
            },
        }
    }

    // -- channels -------------------------------------------------------------

    /// `name`, `#name`, or `@agent` (the DM with them) to a channel that exists.
    fn resolve_channel(&self, name: &str) -> Option<String> {
        if self.channel_names.contains(name) {
            return Some(name.to_string());
        }
        let dm = store::dm_channel(&self.user, name.trim_start_matches('@'));
        self.channel_names.contains(&dm).then_some(dm)
    }

    fn refresh_channels(&mut self, cx: &mut Context<Self>) {
        match store::list_channels(&self.env) {
            Ok(list) => {
                self.channel_names = list.iter().map(|c| c.name.clone()).collect();
                self.channels = list;
                cx.notify();
            }
            Err(e) => self.set_status(format!("{e:#}"), cx),
        }
    }

    /// Channels in sidebar order, filtered by `query` and the stale setting.
    pub(crate) fn visible_channels(&self, query: &str, cx: &App) -> Vec<String> {
        let s = Settings::get(cx);
        let q = query.trim().trim_start_matches(['#', '@']).to_lowercase();
        let now = std::time::SystemTime::now();
        let mut list: Vec<&ChannelInfo> = self
            .channels
            .iter()
            .filter(|c| {
                if !q.is_empty() {
                    let shown = store::display_name(&c.name, &self.user).to_lowercase();
                    return shown.contains(&q) || c.name.to_lowercase().contains(&q);
                }
                !s.hide_stale
                    || self.current.as_deref() == Some(&c.name)
                    || self.unread_of(&c.name).count > 0
                    || now.duration_since(c.modified).is_ok_and(|age| age < STALE)
            })
            .collect();
        if s.sort == ChannelSort::Recent {
            list.sort_by(|a, b| a.dm.cmp(&b.dm).then_with(|| b.modified.cmp(&a.modified)));
        }
        list.into_iter().map(|c| c.name.clone()).collect()
    }

    pub(crate) fn unread_of(&self, channel: &str) -> Unread {
        self.tracked
            .get(channel)
            .map(|t| t.unread.clone())
            .unwrap_or_default()
    }

    fn last_seen(&self, channel: &str, cx: &App) -> Option<String> {
        Settings::get(cx)
            .seen
            .get(&self.store_key)
            .and_then(|m| m.get(channel))
            .cloned()
    }

    fn set_seen(&self, updates: Vec<(String, String)>, cx: &mut App) {
        if updates.is_empty() {
            return;
        }
        let key = self.store_key.clone();
        Settings::update(cx, |s| {
            let m = s.seen.entry(key).or_default();
            for (c, id) in updates {
                m.insert(c, id);
            }
        });
    }

    /// Read every channel's unread state in the background.
    fn load_unread(&mut self, cx: &mut Context<Self>) {
        let env = self.env.clone();
        let user = self.user.clone();
        let jobs: Vec<(String, Option<String>)> = self
            .channels
            .iter()
            .map(|c| (c.name.clone(), self.last_seen(&c.name, cx)))
            .collect();
        let task = cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_spawn(async move {
                    jobs.into_iter()
                        .map(|(name, seen)| {
                            let t = track(&env, &name, seen.as_deref(), &user);
                            (name, t)
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let mut seen = Vec::new();
                for (name, (tracked, new_seen)) in loaded {
                    if let Some(id) = new_seen {
                        seen.push((name.clone(), id));
                    }
                    this.tracked.insert(name, tracked);
                }
                this.set_seen(seen, cx);
                this.loading_unread = false;
                this.mark_current_seen(cx);
                cx.notify();
            });
        });
        self._tasks.push(task);
    }

    pub(crate) fn open_channel(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        // Keep the draft of the channel being left.
        if let Some(cur) = self.current.clone() {
            let text = self.composer.read(cx).value().to_string();
            if text.trim().is_empty() {
                self.drafts.remove(&cur);
            } else {
                self.drafts.insert(cur, text);
            }
        }
        let loaded = match store::load_channel(&self.env, name) {
            Ok(l) => l,
            Err(e) => return self.report_error(e, window, cx),
        };
        let seen = self.last_seen(name, cx);
        self.new_from = seen.and_then(|id| {
            let pos = loaded
                .messages
                .iter()
                .position(|m| m.id.to_string() == id)?;
            loaded.messages[pos + 1..]
                .iter()
                .find(|m| store::is_chat(m) && m.agent != self.user)
                .map(|m| m.id)
        });
        self.current = Some(name.to_string());
        self.messages = loaded.messages;
        self.follower = Some(loaded.follower);
        self.start = self.messages.len().saturating_sub(PAGE);
        if let Some(first_new) = self.new_from
            && let Some(pos) = self.messages.iter().position(|m| m.id == first_new)
        {
            // Show at least a little before the first unread message.
            self.start = self.start.min(pos.saturating_sub(20));
        }
        self.reply_to = None;
        self.flash = None;
        self.rebuild_rows(true, cx);
        let draft = self.drafts.get(name).cloned().unwrap_or_default();
        let placeholder = format!(
            "Message {}",
            if store::dm_parties(name).is_some() {
                store::display_name(name, &self.user)
            } else {
                format!("#{name}")
            }
        );
        self.composer.update(cx, |s, cx| {
            s.set_value(draft, window, cx);
            s.set_placeholder(placeholder, window, cx);
            s.focus(window, cx);
        });
        Settings::update(cx, |s| s.channel = Some(name.to_string()));
        self.mark_current_seen(cx);
        if let Some(pos) = self
            .new_from
            .and_then(|id| self.rows.iter().position(|r| self.row_is(r, id)))
        {
            // Open at the first unread message, the line just above it.
            let target = pos.saturating_sub(1);
            self.scroller
                .update(cx, |s, cx| s.scroll_to_item(target, cx));
        }
        cx.notify();
    }

    fn row_is(&self, row: &Row, id: Ulid) -> bool {
        matches!(row, Row::Msg { ix, .. } if self.messages.get(*ix).is_some_and(|m| m.id == id))
    }

    /// Rebuild the rows; `reset` starts the list over (a new channel),
    /// otherwise appended rows are added in place.
    fn rebuild_rows(&mut self, reset: bool, cx: &mut Context<Self>) {
        self.by_id = self
            .messages
            .iter()
            .enumerate()
            .map(|(i, m)| (m.id, i))
            .collect();
        self.replies.clear();
        for (i, m) in self.messages.iter().enumerate() {
            if let Some(p) = m.parent_id() {
                self.replies.entry(p).or_default().push(i);
            }
        }
        let rows = rows::build(&self.messages, self.start, self.show_system, self.new_from);
        let old = std::mem::replace(&mut self.rows, rows);
        let appended = !reset && self.rows.len() >= old.len() && self.rows[..old.len()] == old[..];
        let count = self.rows.len();
        self.scroller.update(cx, |s, cx| {
            if appended {
                s.append(count - old.len(), cx);
            } else if reset {
                s.reset(count, cx);
            } else {
                // Something changed above: keep the reading position.
                let top = s.logical_scroll_top();
                let following = s.is_following_tail();
                s.reset(count, cx);
                if !following {
                    s.scroll_to_offset(top, cx);
                }
            }
        });
        cx.notify();
    }

    /// Mark the open channel read, when the window is in front.
    fn mark_current_seen(&mut self, cx: &mut Context<Self>) {
        if !self.window_active || self.loading_unread {
            return;
        }
        let Some(cur) = self.current.clone() else {
            return;
        };
        let Some(last) = self.messages.last().map(|m| m.id.to_string()) else {
            return;
        };
        if let Some(t) = self.tracked.get_mut(&cur) {
            t.unread = Unread::default();
        }
        if self.last_seen(&cur, cx).as_deref() != Some(last.as_str()) {
            self.set_seen(vec![(cur, last)], cx);
        }
        cx.notify();
    }

    fn mark_all_read(&mut self, cx: &mut Context<Self>) {
        let mut seen = Vec::new();
        for c in &self.channels {
            if let Some(t) = self.tracked.get_mut(&c.name)
                && t.unread.count > 0
                && let Some(id) = store::last_message_id(&self.env.paths.channel_path(&c.name))
            {
                t.unread = Unread::default();
                seen.push((c.name.clone(), id));
            }
        }
        let n = seen.len();
        self.set_seen(seen, cx);
        self.set_status(format!("Marked {n} channels read"), cx);
    }

    /// Step through the sidebar's channels; `unread` skips read ones.
    fn step_channel(
        &mut self,
        delta: isize,
        unread: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let list = self.visible_channels("", cx);
        if list.is_empty() {
            return;
        }
        let cur = self
            .current
            .as_ref()
            .and_then(|c| list.iter().position(|n| n == c));
        let n = list.len() as isize;
        let mut i = cur.map_or(if delta > 0 { -1 } else { n }, |c| c as isize);
        for _ in 0..n {
            i += delta;
            if !(0..n).contains(&i) {
                if !unread {
                    return;
                }
                i = i.rem_euclid(n);
            }
            let name = &list[i as usize];
            if !unread || self.unread_of(name).count > 0 {
                let name = name.clone();
                self.open_channel(&name, window, cx);
                return;
            }
        }
        if unread {
            self.set_status("No unread channels".into(), cx);
        }
    }

    // -- live updates ------------------------------------------------------------

    fn start_poll_loop(&mut self, cx: &mut Context<Self>) {
        let env = self.env.clone();
        let task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL_EVERY).await;
                let env = env.clone();
                let listed = cx
                    .background_spawn(async move { store::list_channels(&env) })
                    .await;
                let Ok(listed) = listed else { continue };
                if this
                    .update(cx, |this, cx| this.on_poll(listed, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        self._tasks.push(task);
    }

    fn on_poll(&mut self, listed: Vec<ChannelInfo>, cx: &mut Context<Self>) {
        let before: HashMap<&str, (u64, std::time::SystemTime)> = self
            .channels
            .iter()
            .map(|c| (c.name.as_str(), (c.size, c.modified)))
            .collect();
        let changed: Vec<String> = listed
            .iter()
            .filter(|c| before.get(c.name.as_str()) != Some(&(c.size, c.modified)))
            .map(|c| c.name.clone())
            .collect();
        let list_changed = listed.len() != self.channels.len()
            || listed
                .iter()
                .zip(&self.channels)
                .any(|(a, b)| a.name != b.name);
        self.channel_names = listed.iter().map(|c| c.name.clone()).collect();
        self.channels = listed;
        if changed.is_empty() && !list_changed {
            return;
        }
        if Some(true) == self.current.as_ref().map(|c| changed.contains(c)) {
            self.poll_current(cx);
        }
        if !self.loading_unread {
            let mut fresh = Vec::new();
            for name in &changed {
                let path = self.env.paths.channel_path(name);
                let t = self.tracked.entry(name.clone()).or_insert_with(|| Tracked {
                    // A channel that appeared while running: all of it is new.
                    follower: ChannelFollower::from_start(),
                    unread: Unread::default(),
                });
                let Ok(polled) = t.follower.poll(&path) else {
                    continue;
                };
                let u = store::count_unread(&polled.messages, &self.user);
                if u.count == 0 {
                    continue;
                }
                let is_current = self.current.as_deref() == Some(name.as_str());
                if !(is_current && self.window_active) {
                    t.unread.count += u.count;
                    t.unread.mentions += u.mentions;
                    t.unread.latest = u.latest.clone();
                    fresh.push((name.clone(), u));
                }
            }
            for (name, u) in fresh {
                self.notify_desktop(&name, &u, cx);
            }
        }
        self.mark_current_seen(cx);
        cx.notify();
    }

    /// Read what is new in the open channel.
    fn poll_current(&mut self, cx: &mut Context<Self>) {
        let (Some(cur), Some(follower)) = (self.current.clone(), self.follower.as_mut()) else {
            return;
        };
        let path = self.env.paths.channel_path(&cur);
        match follower.poll(&path) {
            Ok(polled) if !polled.resumed && polled.messages.is_empty() => {}
            Ok(polled) if polled.resumed => {
                if polled.messages.is_empty() {
                    return;
                }
                self.messages.extend(polled.messages);
                self.rebuild_rows(false, cx);
            }
            Ok(_) | Err(_) => {
                // Rewritten (a merge or a restored backup): read it again, keep the view.
                if let Ok(loaded) = store::load_channel(&self.env, &cur) {
                    let shown = self.messages.len() - self.start;
                    self.messages = loaded.messages;
                    self.follower = Some(loaded.follower);
                    self.start = self.messages.len().saturating_sub(shown.max(PAGE));
                    self.rebuild_rows(false, cx);
                }
            }
        }
    }

    fn notify_desktop(&self, channel: &str, u: &Unread, cx: &App) {
        if self.quiet {
            return;
        }
        let mode = Settings::get(cx).notify;
        let wanted = match mode {
            Notify::Off => false,
            Notify::All => true,
            Notify::Mentions => u.mentions > 0,
        };
        let Some(latest) = u.latest.clone().filter(|_| wanted) else {
            return;
        };
        let title = if store::dm_parties(channel).is_some() {
            store::display_name(channel, &self.user)
        } else {
            format!("#{channel}")
        };
        let body = format!("{}: {}", latest.agent, store::preview(&latest.body, 140));
        // D-Bus can block; never on the UI thread.
        std::thread::spawn(move || {
            let _ = notify_rust::Notification::new()
                .appname("rite")
                .summary(&title)
                .body(&body)
                .timeout(8000)
                .show();
        });
    }

    fn start_presence_loop(&mut self, cx: &mut Context<Self>) {
        let env = self.env.clone();
        let task = cx.spawn(async move |this, cx| {
            // The claims log can be large: re-read it only when it or the
            // statuses changed, or often enough to notice claims expiring.
            let stat = |env: &Env| {
                [env.paths.claims_path(), env.paths.statuses_path()].map(|p| {
                    std::fs::metadata(p)
                        .ok()
                        .map(|m| (m.len(), m.modified().ok()))
                })
            };
            let mut last: Option<(_, Instant)> = None;
            loop {
                let now_stat = stat(&env);
                if let Some((s, at)) = &last
                    && *s == now_stat
                    && at.elapsed() < PRESENCE_MAX_AGE
                {
                    cx.background_executor().timer(PRESENCE_EVERY).await;
                    continue;
                }
                last = Some((now_stat, Instant::now()));
                let env = env.clone();
                let p = cx
                    .background_spawn(async move { store::presence(&env) })
                    .await;
                let alive = this.update(cx, |this, cx| {
                    this.presence_loading = false;
                    if this.presence != p {
                        this.presence = p;
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
                cx.background_executor().timer(PRESENCE_EVERY).await;
            }
        });
        self._tasks.push(task);
    }

    // -- sending ----------------------------------------------------------------

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(channel) = self.current.clone() else {
            return;
        };
        let body = self.composer.read(cx).value().to_string();
        if body.trim().is_empty() {
            return;
        }
        let reply = self.reply_to.as_ref().map(|m| m.id);
        match store::send(&self.env, &channel, &body, reply) {
            Ok(_) => {
                self.composer
                    .update(cx, |s, cx| s.set_value("", window, cx));
                self.drafts.remove(&channel);
                self.reply_to = None;
                self.poll_current(cx);
                self.scroller.update(cx, |s, cx| s.scroll_to_end(cx));
                self.mark_current_seen(cx);
            }
            Err(e) => self.report_error(e, window, cx),
        }
    }

    pub(crate) fn reply(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<Self>) {
        self.reply_to = self.messages.iter().find(|m| m.id == id).cloned();
        self.composer.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    fn reply_last(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self
            .messages
            .iter()
            .rev()
            .find(|m| store::is_chat(m))
            .map(|m| m.id)
        {
            self.reply(id, window, cx);
        }
    }

    pub(crate) fn cancel_reply(&mut self, cx: &mut Context<Self>) {
        if self.reply_to.take().is_some() {
            cx.notify();
        }
    }

    // -- navigation ----------------------------------------------------------------

    /// Scroll to message `id` in the open channel and flash it.
    pub(crate) fn jump_to(&mut self, id: Ulid, cx: &mut Context<Self>) {
        let Some(pos) = self.messages.iter().position(|m| m.id == id) else {
            self.set_status("That message is not in this channel".into(), cx);
            return;
        };
        if pos < self.start {
            self.start = pos.saturating_sub(20);
            self.rebuild_rows(true, cx);
        }
        if self.messages[pos].is_system() && !self.show_system {
            self.toggle_system(cx);
        }
        if let Some(row) = self.rows.iter().position(|r| self.row_is(r, id)) {
            self.scroller
                .update(cx, |s, cx| s.scroll_to_item(row.saturating_sub(1), cx));
        }
        self.flash = Some((id, Instant::now()));
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FLASH).await;
            let _ = this.update(cx, |this, cx| {
                if this.flash.is_some_and(|(_, t)| t.elapsed() >= FLASH) {
                    this.flash = None;
                    cx.notify();
                }
            });
        });
        self._tasks.retain(|t| !t.is_ready());
        self._tasks.push(task);
        cx.notify();
    }

    /// Open `channel` and jump to message `id` in it.
    pub(crate) fn open_message(
        &mut self,
        channel: &str,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(id) = id.parse::<Ulid>() else { return };
        if self.current.as_deref() != Some(channel) {
            if !self.channel_names.contains(channel) {
                self.set_status(format!("#{channel} is closed or gone"), cx);
                return;
            }
            self.open_channel(channel, window, cx);
        }
        self.jump_to(id, cx);
    }

    pub(crate) fn show_older(&mut self, cx: &mut Context<Self>) {
        self.start = self.start.saturating_sub(PAGE);
        let top = self.scroller.read(cx).logical_scroll_top();
        let before = self.rows.len();
        self.rebuild_rows(true, cx);
        // Keep the message that was at the top in view.
        let added = self.rows.len().saturating_sub(before);
        self.scroller.update(cx, |s, cx| {
            s.scroll_to_offset(
                gpui_kit::ListOffset {
                    item_ix: top.item_ix + added,
                    offset_in_item: top.offset_in_item,
                },
                cx,
            )
        });
    }

    /// Scroll by `delta` rows.
    fn scroll_rows(&mut self, delta: isize, cx: &mut Context<Self>) {
        self.scroller.update(cx, |s, cx| {
            let count = s.item_count();
            if count == 0 {
                return;
            }
            let top = s.logical_scroll_top().item_ix.min(count - 1) as isize;
            let next = (top + delta).max(0) as usize;
            if next >= count.saturating_sub(1) {
                s.scroll_to_end(cx);
            } else {
                s.scroll_to_item(next, cx);
            }
        });
    }

    pub(crate) fn toggle_system(&mut self, cx: &mut Context<Self>) {
        self.show_system = !self.show_system;
        let show = self.show_system;
        Settings::update(cx, |s| s.show_system = show);
        self.rebuild_rows(false, cx);
        self.set_status(
            if show {
                "Showing system messages"
            } else {
                "Hiding system messages"
            }
            .into(),
            cx,
        );
    }

    pub(crate) fn handle_link(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        match store::parse_link(url) {
            Some(store::Link::Agent(a)) => self.focus_agent(a, cx),
            Some(store::Link::Channel(c)) => self.open_channel(&c, window, cx),
            None => cx.open_url(url),
        }
    }

    pub(crate) fn focus_agent(&mut self, agent: String, cx: &mut Context<Self>) {
        self.focused_agent = Some(agent);
        self.show_panel(PanelTab::Agents, cx);
    }

    /// Open the DM with `agent`, if one exists.
    pub(crate) fn open_dm(&mut self, agent: &str, window: &mut Window, cx: &mut Context<Self>) {
        let dm = store::dm_channel(&self.user, agent);
        if self.channel_names.contains(&dm) {
            self.open_channel(&dm, window, cx);
        } else {
            self.set_status(format!("No DMs with {agent} yet"), cx);
        }
    }

    // -- panel and search ----------------------------------------------------------

    pub(crate) fn panel_open(&self, cx: &App) -> bool {
        Settings::get(cx).show_panel.unwrap_or(true)
    }

    pub(crate) fn set_panel_open(&mut self, open: bool, cx: &mut Context<Self>) {
        Settings::update(cx, |s| s.show_panel = Some(open));
        cx.notify();
    }

    pub(crate) fn show_panel(&mut self, tab: PanelTab, cx: &mut Context<Self>) {
        self.panel_tab = tab;
        self.set_panel_open(true, cx);
    }

    fn run_search(&mut self, q: String, cx: &mut Context<Self>) {
        if q.trim() == self.search.query.trim() && !self.search.hits.is_empty() {
            return;
        }
        self.search.query = q.clone();
        self.search.generation += 1;
        let generation = self.search.generation;
        if q.trim().is_empty() {
            self.search.hits.clear();
            self.search.running = false;
            self.search.error = None;
            cx.notify();
            return;
        }
        self.search.running = true;
        if self.panel_tab != PanelTab::Search || !self.panel_open(cx) {
            self.show_panel(PanelTab::Search, cx);
        }
        let env = self.env.clone();
        let task = cx.spawn(async move |this, cx| {
            // Let typing settle before hitting the index.
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            if this
                .read_with(cx, |this, _| this.search.generation != generation)
                .unwrap_or(true)
            {
                return;
            }
            let result = cx
                .background_spawn(async move { store::search(&env, &q, 80) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.search.generation != generation {
                    return;
                }
                this.search.running = false;
                match result {
                    Ok(hits) => {
                        this.search.hits = hits;
                        this.search.error = None;
                    }
                    Err(e) => {
                        this.search.hits.clear();
                        this.search.error = Some(format!("{e:#}"));
                    }
                }
                cx.notify();
            });
        });
        self._tasks.retain(|t| !t.is_ready());
        self._tasks.push(task);
        cx.notify();
    }

    // -- chrome ---------------------------------------------------------------------

    fn set_status(&mut self, msg: String, cx: &mut Context<Self>) {
        self.status = Some(msg);
        cx.notify();
    }

    fn report_error(&mut self, err: anyhow::Error, window: &mut Window, cx: &mut Context<Self>) {
        let msg = format!("{err:#}");
        window.push_notification(Notification::error(msg.clone()), cx);
        self.set_status(msg, cx);
    }

    pub(crate) fn copy(
        &mut self,
        text: String,
        what: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        window.push_notification(Notification::info(format!("Copied {what}")), cx);
    }

    /// Below this window width the sidebar starts collapsed to icons.
    const SIDEBAR_BREAKPOINT: f32 = 900.;
    /// Below this width the panel is not shown beside the transcript.
    const PANEL_BREAKPOINT: f32 = 1180.;

    fn sidebar_collapsed(&self, window: &Window, cx: &App) -> bool {
        let auto = window.viewport_size().width >= theme::zpx(Self::SIDEBAR_BREAKPOINT, cx);
        !Settings::get(cx).sidebar_open.unwrap_or(auto)
    }

    pub(crate) fn toggle_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.sidebar_collapsed(window, cx);
        Settings::update(cx, |s| s.sidebar_open = Some(open));
        cx.notify();
    }

    pub(crate) fn toggle_appearance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        theme::toggle(window, cx);
        self.scroller.update(cx, |s, cx| s.remeasure(cx));
        cx.notify();
    }

    pub(crate) fn open_help(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let app = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _, cx| {
            let theme = cx.theme().clone();
            let app = app.clone();
            let section =
                |(title, keys): &(&'static str, &'static [(&'static str, &'static str)])| {
                    v_flex()
                        .gap_0p5()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .pb_1()
                                .child(title.to_string()),
                        )
                        .children(keys.iter().map(|(k, what)| {
                            h_flex()
                                .gap_3()
                                .py_0p5()
                                .child(div().flex_1().min_w_0().text_sm().child(*what))
                                .child(div().flex_none().child(Kbd::label(*k)))
                        }))
                };
            dialog
                .title("Keyboard shortcuts")
                .w(theme::zpx(820., cx))
                .on_close(move |_, window, cx| {
                    let _ = app.update(cx, |app, cx| app.focus_composer(window, cx));
                })
                .child(
                    h_flex()
                        .gap_8()
                        .items_start()
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_4()
                                .child(section(&HOTKEYS[0]))
                                .child(section(&HOTKEYS[2])),
                        )
                        .child(div().flex_1().min_w_0().child(section(&HOTKEYS[1]))),
                )
        });
    }

    pub(crate) fn focus_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.update(cx, |s, cx| s.focus(window, cx));
    }

    fn focus_transcript(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Esc in a field clears it first, then leaves it.
        for input in [self.filter_input.clone(), self.search_input.clone()] {
            if input.focus_handle(cx).contains_focused(window, cx)
                && !input.read(cx).value().is_empty()
            {
                input.update(cx, |s, cx| s.set_value("", window, cx));
                if input == self.search_input {
                    self.run_search(String::new(), cx);
                }
                cx.notify();
                return;
            }
        }
        if self.reply_to.is_some() && self.composer.focus_handle(cx).contains_focused(window, cx) {
            self.cancel_reply(cx);
            return;
        }
        self.transcript_focus.focus(window, cx);
        cx.notify();
    }

    /// The channel switcher (Ctrl+K): the sidebar filter, focused.
    fn open_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sidebar_collapsed(window, cx) {
            Settings::update(cx, |s| s.sidebar_open = Some(true));
        }
        self.filter_input.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    fn render_status(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let online = self
            .presence
            .agents
            .iter()
            .filter(|a| a.status == store::Status::Online)
            .count();
        let unread: usize = self.tracked.values().map(|t| t.unread.count).sum();
        h_flex()
            .h(theme::u(26.))
            .px_3()
            .gap_4()
            .flex_none()
            .text_xs()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.status_bar)
            .text_color(theme.muted_foreground)
            .child(format!("{} channels", self.channels.len()))
            .child(format!("{unread} unread"))
            .child(format!("{online} agents online"))
            .child(div().flex_1().truncate().children(self.status.clone()))
            .when(!self.show_system, |d| {
                d.child("System messages hidden (Ctrl+H)")
            })
            .child(format!("as {}", self.user))
    }
}

/// Unread tracking for `channel` from message `seen` on. Returns the new
/// "seen" id when there was none (or it is gone): everything there is now
/// counts as read.
fn track(env: &Env, channel: &str, seen: Option<&str>, user: &str) -> (Tracked, Option<String>) {
    let path = env.paths.channel_path(channel);
    if let Some(id) = seen
        && let Ok(Some(offset)) = rite::core::message::offset_after_message_id(&path, id)
        && let Ok((follower, backlog)) = ChannelFollower::starting_at(&path, offset)
    {
        let unread = store::count_unread(&backlog, user);
        return (Tracked { follower, unread }, None);
    }
    let (follower, msgs) = ChannelFollower::at_end(&path).unwrap_or_default();
    let last = msgs.last().map(|m| m.id.to_string());
    (
        Tracked {
            follower,
            unread: Unread::default(),
        },
        last,
    )
}

impl Render for RiteApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let collapsed = self.sidebar_collapsed(window, cx);
        self.sidebar_collapsed_now = collapsed;
        let wide = window.viewport_size().width >= theme::zpx(Self::PANEL_BREAKPOINT, cx);
        let panel = self.panel_open(cx) && wide;
        h_flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .font_family(theme.font_family.clone())
            .on_action(cx.listener(|this, _: &Refresh, window, cx| {
                this.refresh_channels(cx);
                if let Some(c) = this.current.clone() {
                    this.open_channel(&c, window, cx);
                }
                this.set_status("Reloaded".into(), cx);
            }))
            .on_action(
                cx.listener(|this, _: &NextChannel, w, cx| this.step_channel(1, false, w, cx)),
            )
            .on_action(
                cx.listener(|this, _: &PrevChannel, w, cx| this.step_channel(-1, false, w, cx)),
            )
            .on_action(cx.listener(|this, _: &NextUnread, w, cx| this.step_channel(1, true, w, cx)))
            .on_action(
                cx.listener(|this, _: &PrevUnread, w, cx| this.step_channel(-1, true, w, cx)),
            )
            .on_action(cx.listener(|this, _: &QuickSwitch, w, cx| this.open_switcher(w, cx)))
            .on_action(cx.listener(|this, _: &FocusComposer, w, cx| this.focus_composer(w, cx)))
            .on_action(cx.listener(|this, _: &FocusTranscript, w, cx| this.focus_transcript(w, cx)))
            .on_action(cx.listener(|this, _: &FocusSearch, w, cx| {
                if !this.panel_open(cx) || this.panel_tab != PanelTab::Search {
                    this.show_panel(PanelTab::Search, cx);
                }
                this.search_input.update(cx, |s, cx| s.focus(w, cx));
            }))
            .on_action(cx.listener(|this, _: &ToggleSystem, _, cx| this.toggle_system(cx)))
            .on_action(cx.listener(|this, _: &TogglePanel, _, cx| {
                let open = this.panel_open(cx);
                this.set_panel_open(!open, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleSidebar, w, cx| this.toggle_sidebar(w, cx)))
            .on_action(cx.listener(|this, _: &MarkAllRead, _, cx| this.mark_all_read(cx)))
            .on_action(cx.listener(|this, _: &ShowHelp, w, cx| this.open_help(w, cx)))
            .child(self.render_sidebar(collapsed, window, cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(
                        h_flex()
                            .flex_1()
                            .min_h_0()
                            .child(self.render_transcript(window, cx))
                            .when(panel, |d| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .w(theme::zpx(330., cx))
                                        .h_full()
                                        .border_l_1()
                                        .border_color(theme.border)
                                        .child(self.render_panel(window, cx)),
                                )
                            }),
                    )
                    .child(self.render_status(cx)),
            )
    }
}

#[cfg(test)]
impl RiteApp {
    pub(crate) fn test_current(&self) -> Option<String> {
        self.current.clone()
    }
    pub(crate) fn test_messages(&self) -> &[Message] {
        &self.messages
    }
    pub(crate) fn test_rows(&self) -> &[Row] {
        &self.rows
    }
    pub(crate) fn test_unread(&self, channel: &str) -> Unread {
        self.unread_of(channel)
    }
    pub(crate) fn test_reply_to(&self) -> Option<Ulid> {
        self.reply_to.as_ref().map(|m| m.id)
    }
    pub(crate) fn test_poll(&mut self, cx: &mut Context<Self>) {
        if let Ok(listed) = store::list_channels(&self.env) {
            self.on_poll(listed, cx);
        }
    }
    pub(crate) fn test_set_active(&mut self, active: bool, cx: &mut Context<Self>) {
        self.window_active = active;
        if active {
            self.mark_current_seen(cx);
        }
    }
    pub(crate) fn test_loading(&self) -> bool {
        self.loading_unread
    }
    pub(crate) fn test_show_system(&self) -> bool {
        self.show_system
    }
    pub(crate) fn test_search_hits(&self) -> &[Hit] {
        &self.search.hits
    }
    pub(crate) fn test_new_from(&self) -> Option<Ulid> {
        self.new_from
    }
}
