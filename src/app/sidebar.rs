//! Left sidebar: channels and DMs with unread counts, a channel filter,
//! and the user's footer.

use super::RiteApp;
use crate::icons::{self, Lucide};
use crate::settings::{self, ChannelSort, Notify, Settings};
use crate::store;
use crate::theme::{self, u};
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::Input,
    menu::{DropdownMenu as _, PopupMenuItem},
    sidebar::{Sidebar, SidebarFooter, SidebarGroup, SidebarHeader, SidebarMenu, SidebarMenuItem},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

/// A sidebar group whose header chevron folds it; remembered in settings.
fn foldable(
    name: &'static str,
    menu: SidebarMenu,
    extra: Option<AnyElement>,
    this: &WeakEntity<RiteApp>,
    cx: &App,
) -> SidebarGroup<SidebarMenu> {
    let folded = Settings::get(cx).folded_groups.iter().any(|g| g == name);
    let this = this.clone();
    let extra = std::cell::RefCell::new(extra);
    let group = SidebarGroup::new(name).suffix(move |_, _| {
        let this = this.clone();
        h_flex()
            .gap_0p5()
            .children(extra.borrow_mut().take())
            .child(
                Button::new(SharedString::from(format!("fold-{name}")))
                    .ghost()
                    .xsmall()
                    .icon(if folded {
                        IconName::ChevronRight
                    } else {
                        IconName::ChevronDown
                    })
                    .tooltip(if folded { "Expand" } else { "Collapse" })
                    .on_click(move |_, _, cx| {
                        Settings::update(cx, |s| {
                            if folded {
                                s.folded_groups.retain(|g| g != name);
                            } else {
                                s.folded_groups.push(name.to_string());
                            }
                        });
                        let _ = this.update(cx, |_, cx| cx.notify());
                    }),
            )
    });
    if folded { group } else { group.child(menu) }
}

/// The unread badge: red for mentions, quiet otherwise.
fn unread_badge(
    count: usize,
    mentions: usize,
) -> impl Fn(&mut Window, &mut App) -> AnyElement + 'static {
    move |_, cx| {
        let t = cx.theme();
        if count == 0 {
            return div().into_any_element();
        }
        let (bg, fg, n) = if mentions > 0 {
            (t.red, gpui_kit::white(), mentions)
        } else {
            (t.muted, t.muted_foreground, count)
        };
        div()
            .px(u(6.))
            .min_w(u(18.))
            .h(u(18.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(bg)
            .text_color(fg)
            .text_xs()
            .child(if n > 99 {
                "99+".to_string()
            } else {
                n.to_string()
            })
            .into_any_element()
    }
}

impl RiteApp {
    pub(super) fn render_sidebar(
        &mut self,
        collapsed: bool,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme().clone();
        let this = cx.entity().downgrade();
        let query = self.filter_input.read(cx).value().to_string();
        let visible = self.visible_channels(&query, cx);
        let (dms, public): (Vec<String>, Vec<String>) = visible
            .into_iter()
            .partition(|c| store::dm_parties(c).is_some());

        let item = |name: &str, cx: &App| {
            let unread = self.unread_of(name);
            let is_dm = store::dm_parties(name).is_some();
            let label = store::display_name(name, &self.user);
            let mine = store::is_dm_with(name, &self.user);
            let active = self.current.as_deref() == Some(name);
            // Read channels are quiet; unread ones stand out by color, since
            // weight does not always render.
            let color = if unread.count > 0 || active {
                theme.foreground
            } else {
                theme.muted_foreground
            };
            let icon = if is_dm {
                let (a, b) = store::dm_parties(name).unwrap_or_default();
                let other = if a == self.user { b } else { a };
                Icon::new(if mine {
                    Lucide::AtSign
                } else {
                    Lucide::MessagesSquare
                })
                .text_color(icons::agent_color(&other, cx))
            } else {
                Icon::new(Lucide::Hash).text_color(color)
            };
            let this = this.clone();
            let open = name.to_string();
            SidebarMenuItem::new(label)
                .id(SharedString::from(format!("ch-{name}")))
                .icon(icon)
                .active(active)
                .label_style(StyleRefinement::default().text_color(color))
                .suffix(unread_badge(unread.count, unread.mentions))
                .on_click(move |_, window, cx| {
                    let _ = this.update(cx, |this, cx| this.open_channel(&open, window, cx));
                })
        };

        let channels_menu = SidebarMenu::new().children(public.iter().map(|c| item(c, cx)));
        let dms_menu = SidebarMenu::new().children(dms.iter().map(|c| item(c, cx)));

        let options = {
            let this = this.clone();
            let s = Settings::get(cx).clone();
            Button::new("channel-options")
                .ghost()
                .xsmall()
                .icon(Lucide::ListFilter)
                .tooltip("Sort and filter")
                .dropdown_menu(move |menu, _, _| {
                    let set = |f: fn(&mut Settings)| {
                        let this = this.clone();
                        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                            Settings::update(cx, f);
                            let _ = this.update(cx, |_, cx| cx.notify());
                        }
                    };
                    menu.label("Sort")
                        .item(
                            PopupMenuItem::new("By name")
                                .checked(s.sort == ChannelSort::Name)
                                .on_click(set(|s| s.sort = ChannelSort::Name)),
                        )
                        .item(
                            PopupMenuItem::new("By recent activity")
                                .checked(s.sort == ChannelSort::Recent)
                                .on_click(set(|s| s.sort = ChannelSort::Recent)),
                        )
                        .separator()
                        .item(
                            PopupMenuItem::new("Hide channels quiet for 30 days")
                                .checked(s.hide_stale)
                                .on_click(set(|s| s.hide_stale = !s.hide_stale)),
                        )
                })
                .into_any_element()
        };

        let empty = public.is_empty() && dms.is_empty();
        let header = SidebarHeader::new().when(collapsed, |h| h.p_0()).child(
            v_flex()
                .w_full()
                .gap_2()
                .child(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .overflow_hidden()
                        .gap_2()
                        .items_center()
                        .when(collapsed, |d| d.justify_center())
                        .child(
                            div()
                                .size(if collapsed {
                                    DefiniteLength::from(px(32.))
                                } else {
                                    DefiniteLength::from(u(30.))
                                })
                                .flex_none()
                                .rounded(theme.radius_lg)
                                .bg(theme.blue)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    Icon::new(Lucide::MessagesSquare)
                                        .text_color(gpui_kit::white())
                                        .small(),
                                ),
                        )
                        .when(!collapsed, |d| {
                            d.child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().text_sm().truncate().child("rite"))
                                    .child(
                                        div()
                                            .text_xs()
                                            .truncate()
                                            .text_color(theme.muted_foreground)
                                            .child(settings::short_path(
                                                self.env.paths.data_dir(),
                                                30,
                                            )),
                                    ),
                            )
                        }),
                )
                .when(!collapsed, |d| {
                    d.child(
                        div().key_context(super::FIELD_CONTEXT).child(
                            Input::new(&self.filter_input)
                                .small()
                                .prefix(
                                    Icon::new(IconName::Search)
                                        .small()
                                        .text_color(theme.muted_foreground),
                                )
                                .cleanable(true),
                        ),
                    )
                })
                .when(empty && !collapsed, |d| {
                    d.child(div().text_xs().text_color(theme.muted_foreground).child(
                        if query.is_empty() {
                            "No channels yet. Start one with `rite send general hello`."
                        } else {
                            "No channel matches."
                        },
                    ))
                }),
        );

        let notify = Settings::get(cx).notify;
        let footer = SidebarFooter::new().child(
            h_flex()
                .w_full()
                .gap_2()
                .items_center()
                .when(collapsed, |d| d.flex_col())
                .when(!collapsed, |d| {
                    d.child(transcript_avatar(&self.user, 24., cx)).child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .child(self.user.clone()),
                    )
                })
                .child({
                    let this = this.clone();
                    Button::new("notify")
                        .ghost()
                        .small()
                        .icon(if notify == Notify::Off {
                            Icon::new(Lucide::BellOff)
                        } else {
                            Icon::new(IconName::Bell)
                        })
                        .tooltip("Desktop notifications")
                        .dropdown_menu(move |mut menu, _, _| {
                            menu = menu.label("Notify me about");
                            for n in Notify::ALL {
                                let this = this.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(n.label()).checked(n == notify).on_click(
                                        move |_, _, cx| {
                                            Settings::update(cx, |s| s.notify = n);
                                            let _ = this.update(cx, |_, cx| cx.notify());
                                        },
                                    ),
                                );
                            }
                            menu
                        })
                })
                .child(
                    Button::new("collapse-sidebar")
                        .ghost()
                        .small()
                        .icon(IconName::PanelLeft)
                        .tooltip("Collapse sidebar (Ctrl+B)")
                        .on_click(
                            cx.listener(|this, _, window, cx| this.toggle_sidebar(window, cx)),
                        ),
                )
                .child(
                    Button::new("theme-toggle")
                        .ghost()
                        .small()
                        .icon(if theme::is_dark(cx) {
                            IconName::Sun
                        } else {
                            IconName::Moon
                        })
                        .tooltip("Light / dark")
                        .on_click(
                            cx.listener(|this, _, window, cx| this.toggle_appearance(window, cx)),
                        ),
                )
                .child(
                    Button::new("shortcuts")
                        .ghost()
                        .small()
                        .icon(Lucide::Keyboard)
                        .tooltip("Keyboard shortcuts (?)")
                        .on_click(cx.listener(|this, _, window, cx| this.open_help(window, cx))),
                ),
        );

        Sidebar::new("sidebar")
            .when(!collapsed, |s| s.w(theme::zpx(260., cx)))
            .collapsed(collapsed)
            .header(header)
            .footer(footer)
            .when(!public.is_empty(), |s| {
                s.child(foldable(
                    "Channels",
                    channels_menu,
                    Some(options),
                    &this,
                    cx,
                ))
            })
            .when(!dms.is_empty(), |s| {
                s.child(foldable("Direct messages", dms_menu, None, &this, cx))
            })
    }
}

/// A rounded avatar with an agent's initials in their color.
pub(super) fn transcript_avatar(name: &str, size: f32, cx: &App) -> Div {
    div()
        .size(u(size))
        .flex_none()
        .rounded(cx.theme().radius_lg)
        .bg(icons::avatar_color(name, cx))
        .text_color(icons::agent_color(name, cx))
        .flex()
        .items_center()
        .justify_center()
        .text_size(u(size * 0.42))
        .child(icons::initials(name))
}
