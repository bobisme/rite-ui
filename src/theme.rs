//! Theme setup: follow the system appearance unless the user picked one,
//! then tune GPUI Kit's defaults toward a denser desktop look.

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{App, Global, Pixels, Rems, Window, px, rems};

/// Which appearance to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

/// The appearance the user chose, so system changes are followed only
/// while it is [`Appearance::System`].
struct Choice(Appearance);
impl Global for Choice {}

pub fn apply(appearance: Appearance, window: Option<&mut Window>, cx: &mut App) {
    cx.set_global(Choice(appearance));
    match appearance {
        Appearance::System => Theme::sync_system_appearance(window, cx),
        Appearance::Light => Theme::change(ThemeMode::Light, window, cx),
        Appearance::Dark => Theme::change(ThemeMode::Dark, window, cx),
    }
    tune(cx);
}

/// The UI zoom factor: 1.0 is 100%.
struct Zoom(f32);
impl Global for Zoom {}

/// Zoom levels Ctrl/Cmd +/- step through.
const ZOOM_STEPS: &[f32] = &[0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];

/// Base body text size at 100%; layout sizes are written against it.
const BASE_FONT: f32 = 14.;

pub fn zoom(cx: &App) -> f32 {
    cx.try_global::<Zoom>().map_or(1., |z| z.0)
}

/// Set the zoom factor (snapped to a known step) and re-tune the theme.
pub fn set_zoom(z: f32, cx: &mut App) {
    let z = ZOOM_STEPS
        .iter()
        .copied()
        .min_by(|a, b| (a - z).abs().total_cmp(&(b - z).abs()))
        .unwrap_or(1.);
    cx.set_global(Zoom(z));
    tune(cx);
}

/// Next zoom step up (`dir > 0`), down (`dir < 0`), or back to 100% (`0`).
pub fn step_zoom(dir: i32, cx: &mut App) -> f32 {
    let cur = zoom(cx);
    let next = match dir.signum() {
        1 => ZOOM_STEPS.iter().copied().find(|&s| s > cur + 0.001),
        -1 => ZOOM_STEPS.iter().rev().copied().find(|&s| s < cur - 0.001),
        _ => Some(1.),
    }
    .unwrap_or(cur);
    set_zoom(next, cx);
    next
}

/// A layout length that scales with zoom: `n` is pixels at 100%. Rems
/// follow the window's rem size, which GPUI Kit sets from the font size.
pub fn u(n: f32) -> Rems {
    rems(n / BASE_FONT)
}

/// Pixels at the current zoom, for APIs that take [`Pixels`].
pub fn zpx(n: f32, cx: &App) -> Pixels {
    px(n * zoom(cx))
}

pub fn is_dark(cx: &App) -> bool {
    Theme::global(cx).is_dark()
}

fn tune(cx: &mut App) {
    let z = zoom(cx);
    Theme::update(cx, |t| {
        // Desktop density: 14px body text instead of the web-sized default.
        t.font_size = px(BASE_FONT * z);
        t.mono_font_size = px(12.5 * z);
        t.radius = px(6. * z);
        t.radius_lg = px(8. * z);
        // A blue accent for selection, like native list views.
        let accent = t.colors.blue;
        let dark = t.is_dark();
        t.colors.list_active = accent.opacity(if dark { 0.22 } else { 0.14 });
        t.colors.list_active_border = accent;
        t.colors.sidebar_accent = accent.opacity(if dark { 0.20 } else { 0.12 });
        t.colors.ring = accent;
        // Dim the window behind dialogs enough to tell them apart: dialogs
        // share the window's background color.
        t.colors.overlay = gpui_kit::black().opacity(if dark { 0.55 } else { 0.25 });
    });
}

/// Re-read the system appearance, unless the user picked light or dark.
pub fn system_changed(window: &mut Window, cx: &mut App) {
    if cx
        .try_global::<Choice>()
        .is_none_or(|c| c.0 == Appearance::System)
    {
        apply(Appearance::System, Some(window), cx);
    }
}

/// Switch between light and dark; stops following the system.
pub fn toggle(window: &mut Window, cx: &mut App) {
    let next = if is_dark(cx) {
        Appearance::Light
    } else {
        Appearance::Dark
    };
    apply(next, Some(window), cx);
}
