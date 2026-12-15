//! Settings that persist between runs: where you were, what you have read,
//! and view preferences. Stored as JSON in `$XDG_CONFIG_HOME/rite-ui/`
//! (default `~/.config/rite-ui/settings.json`).

use gpui_kit::{App, Global};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

/// When to show a desktop notification for a message in another channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Notify {
    /// Mentions of you and DMs to you.
    #[default]
    Mentions,
    /// Every chat message.
    All,
    Off,
}

impl Notify {
    pub const ALL: [Notify; 3] = [Notify::Mentions, Notify::All, Notify::Off];
    pub fn label(self) -> &'static str {
        match self {
            Notify::Mentions => "Mentions and DMs",
            Notify::All => "All messages",
            Notify::Off => "Off",
        }
    }
}

/// How the sidebar orders channels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelSort {
    /// `general` first, then A–Z, as in the TUI.
    #[default]
    Name,
    /// Most recent activity first.
    Recent,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The channel open when the app last closed.
    pub channel: Option<String>,
    /// Per data directory, per channel: the id of the last message seen.
    pub seen: HashMap<String, HashMap<String, String>>,
    /// Show hook firings and other system records (Ctrl+H).
    pub show_system: bool,
    /// The right-hand panel (agents, claims, search).
    pub show_panel: Option<bool>,
    /// Sidebar groups the user folded, by name.
    pub folded_groups: Vec<String>,
    pub sidebar_open: Option<bool>,
    pub notify: Notify,
    pub sort: ChannelSort,
    /// Hide channels with no message in the last 30 days.
    pub hide_stale: bool,
    /// UI zoom factor; `None` is 100%.
    pub zoom: Option<f32>,
}

impl Global for Settings {}

impl Settings {
    fn path() -> Option<PathBuf> {
        if cfg!(test) {
            return None;
        }
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        Some(base.join("rite-ui").join("settings.json"))
    }

    pub fn load() -> Self {
        Self::path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    fn save(&self) {
        let Some(path) = Self::path() else { return };
        let result = (|| -> std::io::Result<()> {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            // Write then rename, so a crash never leaves half a file.
            let tmp = path.with_extension("json.tmp");
            std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
            std::fs::rename(tmp, &path)
        })();
        if let Err(e) = result {
            tracing::warn!("could not save {}: {e}", path.display());
        }
    }

    pub fn get(cx: &App) -> &Self {
        static DEFAULT: std::sync::LazyLock<Settings> = std::sync::LazyLock::new(Settings::default);
        cx.try_global::<Self>().unwrap_or(&DEFAULT)
    }

    /// Change the settings and save them.
    pub fn update(cx: &mut App, f: impl FnOnce(&mut Self)) {
        if !cx.has_global::<Self>() {
            cx.set_global(Self::default());
        }
        let s = cx.global_mut::<Self>();
        f(s);
        s.save();
    }
}

/// `~/foo` for paths under the home directory.
pub fn display_path(path: &std::path::Path) -> String {
    if let Some(home) = std::env::var_os("HOME")
        && let Ok(rest) = path.strip_prefix(&home)
    {
        return format!("~/{}", rest.display());
    }
    path.display().to_string()
}

/// [`display_path`], cut from the left to at most `max` characters.
pub fn short_path(path: &std::path::Path, max: usize) -> String {
    let full = display_path(path);
    let n = full.chars().count();
    if n <= max {
        return full;
    }
    let tail: String = full.chars().skip(n + 1 - max).collect();
    format!("…{tail}")
}
