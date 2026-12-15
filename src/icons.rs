//! Icons: the GPUI Kit defaults plus the Lucide icons this app needs, and
//! the stable color each agent is drawn in.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{App, AssetSource, Hsla, Result, SharedString};
use std::borrow::Cow;

pub use gpui_kit::assets::IconName as Lucide;

gpui_kit::assets::icon_assets!(
    pub ExtraIcons,
    [
        Activity,
        AtSign,
        BellOff,
        Circle,
        CornerDownRight,
        Hash,
        Keyboard,
        Link,
        ListFilter,
        Lock,
        MessagesSquare,
        Paperclip,
        Reply,
        SendHorizontal,
        Users,
        X,
        Zap
    ]
);

/// Default component icons plus [`ExtraIcons`].
pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(bytes) = ExtraIcons.load(path)? {
            return Ok(Some(bytes));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::Assets.list(path)?;
        paths.extend(ExtraIcons.list(path)?);
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}

/// FNV-1a: stable across runs and Rust versions.
fn hash(s: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for b in s.bytes() {
        h = (h ^ u32::from(b)).wrapping_mul(0x0100_0193);
    }
    h
}

/// A stable hue in 0..1 for a name. Sub-agents (`lead/0/worker`) share
/// their lead's hue, so a team reads as one color family.
fn hue(name: &str) -> f32 {
    let root = name.split('/').next().unwrap_or(name);
    (hash(root) % 24) as f32 / 24.
}

/// The color an agent's name is drawn in, tuned for light or dark.
pub fn agent_color(name: &str, cx: &App) -> Hsla {
    if cx.theme().is_dark() {
        gpui_kit::hsla(hue(name), 0.62, 0.70, 1.)
    } else {
        gpui_kit::hsla(hue(name), 0.58, 0.40, 1.)
    }
}

/// The background of an agent's avatar.
pub fn avatar_color(name: &str, cx: &App) -> Hsla {
    if cx.theme().is_dark() {
        gpui_kit::hsla(hue(name), 0.45, 0.32, 1.)
    } else {
        gpui_kit::hsla(hue(name), 0.55, 0.86, 1.)
    }
}

/// Up to two letters for an avatar: `swift-falcon` → `SF`, `bob` → `B`.
pub fn initials(name: &str) -> String {
    let leaf = name.rsplit('/').next().unwrap_or(name);
    let mut parts = leaf
        .split(['-', '_', '.', ' '])
        .filter(|p| !p.is_empty())
        .filter_map(|p| p.chars().next());
    let first = parts.next();
    let second = parts.next();
    first
        .into_iter()
        .chain(second)
        .flat_map(char::to_uppercase)
        .collect()
}

/// A label's color, from a hash of its name.
pub fn label_color(label: &str, cx: &App) -> Hsla {
    let hue = (hash(label) % 12) as f32 / 12.;
    if cx.theme().is_dark() {
        gpui_kit::hsla(hue, 0.65, 0.70, 1.)
    } else {
        gpui_kit::hsla(hue, 0.60, 0.38, 1.)
    }
}

/// A small label tag in the label's color.
pub fn label_tag(label: &str, cx: &App) -> gpui_kit::component::tag::Tag {
    use gpui_kit::component::Sizable as _;
    let c = label_color(label, cx);
    gpui_kit::component::tag::Tag::custom(c.opacity(0.12), c, c.opacity(0.35)).xsmall()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_take_the_leaf_words() {
        assert_eq!(initials("swift-falcon"), "SF");
        assert_eq!(initials("bob"), "B");
        assert_eq!(initials("lead/0/quiet-owl"), "QO");
        assert_eq!(initials(""), "");
    }

    #[test]
    fn teams_share_a_hue() {
        assert_eq!(hue("lead"), hue("lead/0/worker"));
    }
}
