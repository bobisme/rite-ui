//! The right-hand panel: who is around (agents and their status), what is
//! claimed, and message search.

use super::sidebar::transcript_avatar;
use super::{PanelTab, RiteApp};
use crate::icons::{self, Lucide};
use crate::rows;
use crate::store::{self, Status};
use crate::theme::u;
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    h_flex,
    input::Input,
    scroll::ScrollableElement as _,
    tab::{Tab, TabBar},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

fn dot(status: Option<Status>, cx: &App) -> Div {
    let t = cx.theme();
    let d = div().size(u(8.)).flex_none().rounded_full();
    match status {
        Some(Status::Online) => d.bg(t.green),
        Some(Status::Away) => d.bg(t.muted_foreground.opacity(0.6)),
        None => d.border_1().border_color(t.muted_foreground.opacity(0.6)),
    }
}

impl RiteApp {
    pub(super) fn render_panel(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme().clone();
        let tab = self.panel_tab;
        let selected = match tab {
            PanelTab::Agents => 0,
            PanelTab::Claims => 1,
            PanelTab::Search => 2,
        };
        let online = self
            .presence
            .agents
            .iter()
            .filter(|a| a.status == Status::Online)
            .count();
        let body = match tab {
            PanelTab::Agents => self.render_agents(cx).into_any_element(),
            PanelTab::Claims => self.render_claims(cx).into_any_element(),
            PanelTab::Search => self.render_search(cx).into_any_element(),
        };
        v_flex()
            .size_full()
            .overflow_hidden()
            .bg(theme.sidebar)
            .child(
                h_flex()
                    .h(u(52.))
                    .flex_none()
                    .px_2()
                    .items_center()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        TabBar::new("panel-tabs")
                            .segmented()
                            .small()
                            .flex_1()
                            .selected_index(selected)
                            .child(Tab::new().label(format!("Agents {online}")))
                            .child(
                                Tab::new().label(format!("Claims {}", self.presence.claims.len())),
                            )
                            .child(Tab::new().label("Search"))
                            .on_click(cx.listener(|this, ix: &usize, window, cx| {
                                this.panel_tab = match ix {
                                    0 => PanelTab::Agents,
                                    1 => PanelTab::Claims,
                                    _ => PanelTab::Search,
                                };
                                if this.panel_tab == PanelTab::Search {
                                    this.search_input.update(cx, |s, cx| s.focus(window, cx));
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("close-panel")
                            .ghost()
                            .xsmall()
                            .icon(Lucide::X)
                            .tooltip("Hide panel (Ctrl+I)")
                            .on_click(cx.listener(|this, _, _, cx| this.set_panel_open(false, cx))),
                    ),
            )
            .child(div().flex_1().min_h_0().child(body))
    }

    fn render_agent_card(&self, name: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let info = self.presence.agents.iter().find(|a| a.name == name);
        let claims: Vec<_> = self
            .presence
            .claims
            .iter()
            .filter(|c| c.agent == name)
            .collect();
        let now = self.env.now();
        let has_dm = self
            .channel_names
            .contains(&store::dm_channel(&self.user, name));
        let status_text = match info.map(|i| i.status) {
            Some(Status::Online) => "Online",
            Some(Status::Away) => "Away",
            None => "Offline",
        };
        let who = name.to_string();
        let who2 = name.to_string();
        v_flex()
            .m_2()
            .p_3()
            .gap_2()
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(transcript_avatar(name, 40., cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .text_color(icons::agent_color(name, cx))
                                    .child(name.to_string()),
                            )
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(dot(info.map(|i| i.status), cx))
                                    .child(status_text),
                            ),
                    )
                    .child(
                        Button::new("close-agent")
                            .ghost()
                            .xsmall()
                            .icon(Lucide::X)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.focused_agent = None;
                                cx.notify();
                            })),
                    ),
            )
            .children(
                info.and_then(|i| i.message.clone())
                    .map(|m| div().text_sm().text_color(theme.foreground).child(m)),
            )
            .when(!claims.is_empty(), |d| {
                d.child(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child("Holding"),
                        )
                        .children(claims.iter().flat_map(|c| {
                            let left = rows::until(c.expires_at, now);
                            let theme = theme.clone();
                            c.patterns.iter().map(move |p| {
                                h_flex()
                                    .gap_2()
                                    .text_xs()
                                    .child(
                                        Icon::new(Lucide::Lock).xsmall().text_color(theme.yellow),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .font_family(theme.mono_font_family.clone())
                                            .child(p.clone()),
                                    )
                                    .child(
                                        div()
                                            .flex_none()
                                            .text_color(theme.muted_foreground)
                                            .child(left.clone()),
                                    )
                            })
                        })),
                )
            })
            .child(
                h_flex()
                    .gap_2()
                    .pt_1()
                    .when(has_dm, |d| {
                        d.child(
                            Button::new("open-dm")
                                .outline()
                                .xsmall()
                                .icon(Lucide::AtSign)
                                .label("Direct messages")
                                .on_click(
                                    cx.listener(move |this, _, w, cx| this.open_dm(&who, w, cx)),
                                ),
                        )
                    })
                    .child(
                        Button::new("mention")
                            .outline()
                            .xsmall()
                            .label("Mention")
                            .tooltip("Add @name to your message")
                            .on_click(cx.listener(move |this, _, w, cx| {
                                let mention = format!("@{who2} ");
                                this.composer.update(cx, |s, cx| {
                                    let cur = s.value().to_string();
                                    let sep = if cur.is_empty() || cur.ends_with(' ') {
                                        ""
                                    } else {
                                        " "
                                    };
                                    s.set_value(format!("{cur}{sep}{mention}"), w, cx);
                                    s.focus(w, cx);
                                });
                            })),
                    ),
            )
    }

    fn render_agents(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let tree = store::agent_tree(&self.presence.agents, self.show_offline);
        let card = self
            .focused_agent
            .clone()
            .map(|a| self.render_agent_card(&a, cx).into_any_element());
        let empty = tree.is_empty();
        let this = cx.entity().downgrade();
        v_flex()
            .id("agents-scroll")
            .size_full()
            .child(
                h_flex().px_3().py_2().flex_none().child(
                    Checkbox::new("show-offline")
                        .small()
                        .label("Show offline")
                        .checked(self.show_offline)
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.show_offline = *checked;
                            cx.notify();
                        })),
                ),
            )
            .children(card)
            .when(empty, |d| {
                d.child(
                    div()
                        .p_4()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(if self.presence_loading {
                            "Reading claims…"
                        } else if !self.show_offline {
                            "No agents online."
                        } else {
                            "Nobody has held a claim in the last day."
                        }),
                )
            })
            .child(v_flex().py_1().children(tree.into_iter().map(|row| {
                let status = row.info.as_ref().map(|i| i.status);
                let selected = self.focused_agent.as_deref() == Some(row.path.as_str());
                let path = row.path.clone();
                let this = this.clone();
                let msg = row
                    .info
                    .as_ref()
                    .filter(|i| i.status == Status::Online)
                    .and_then(|i| i.message.clone());
                let color = match status {
                    Some(Status::Online) => icons::agent_color(&row.path, cx),
                    _ => theme.muted_foreground,
                };
                h_flex()
                    .id(SharedString::from(format!("agent-{}", row.path)))
                    .items_center()
                    .gap_2()
                    .text_sm()
                    .mx_1()
                    .px_2()
                    .py_1()
                    .pl(u(8. + 16. * row.depth as f32))
                    .rounded(theme.radius)
                    .cursor_pointer()
                    .when(selected, |d| d.bg(theme.sidebar_accent))
                    .hover(|s| s.bg(theme.sidebar_accent.opacity(0.6)))
                    .child(dot(status, cx))
                    .child(
                        div()
                            .min_w_0()
                            .when(msg.is_some(), |d| d.flex_none().max_w(relative(0.6)))
                            .truncate()
                            .text_color(color)
                            .child(row.label.clone()),
                    )
                    .children(msg.map(|m| {
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap_2()
                            .text_color(theme.muted_foreground)
                            .child("·")
                            .child(div().min_w_0().truncate().child(m))
                    }))
                    .on_click(move |_, _, cx| {
                        let path = path.clone();
                        let _ = this.update(cx, |this, cx| this.focus_agent(path, cx));
                    })
            })))
            .overflow_y_scrollbar()
    }

    fn render_claims(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let now = self.env.now();
        let mut groups: Vec<(String, Vec<&store::ClaimInfo>)> = Vec::new();
        for c in &self.presence.claims {
            match groups.last_mut() {
                Some((a, list)) if *a == c.agent => list.push(c),
                _ => groups.push((c.agent.clone(), vec![c])),
            }
        }
        let this = cx.entity().downgrade();
        v_flex()
            .id("claims-scroll")
            .size_full()
            .py_1()
            .when(groups.is_empty(), |d| {
                d.child(
                    div()
                        .p_4()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(if self.presence_loading {
                            "Reading claims…"
                        } else {
                            "No active claims."
                        }),
                )
            })
            .children(groups.into_iter().map(|(agent, claims)| {
                let this = this.clone();
                let who = agent.clone();
                v_flex()
                    .px_3()
                    .py_2()
                    .gap_1()
                    .border_b_1()
                    .border_color(theme.border.opacity(0.5))
                    .child(
                        div()
                            .id(SharedString::from(format!("claims-of-{agent}")))
                            .text_sm()
                            .cursor_pointer()
                            .text_color(icons::agent_color(&agent, cx))
                            .hover(|s| s.underline())
                            .child(agent.clone())
                            .on_click(move |_, _, cx| {
                                let who = who.clone();
                                let _ = this.update(cx, |this, cx| this.focus_agent(who, cx));
                            }),
                    )
                    .children(claims.into_iter().map(|c| {
                        v_flex()
                            .gap_0p5()
                            .children(c.patterns.iter().map(|p| {
                                h_flex()
                                    .gap_2()
                                    .text_xs()
                                    .child(
                                        Icon::new(Lucide::Lock).xsmall().text_color(theme.yellow),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .font_family(theme.mono_font_family.clone())
                                            .child(p.clone()),
                                    )
                            }))
                            .child(
                                h_flex()
                                    .pl(u(18.))
                                    .gap_2()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .children(
                                        c.message
                                            .clone()
                                            .map(|m| div().flex_1().min_w_0().truncate().child(m)),
                                    )
                                    .child(div().flex_none().child(rows::until(c.expires_at, now))),
                            )
                    }))
            }))
            .overflow_y_scrollbar()
    }

    fn render_search(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let now = self.env.now();
        let this = cx.entity().downgrade();
        let s = &self.search;
        v_flex()
            .size_full()
            .child(
                div()
                    .p_2()
                    .flex_none()
                    .key_context(super::FIELD_CONTEXT)
                    .child(
                        Input::new(&self.search_input)
                            .small()
                            .prefix(
                                Icon::new(IconName::Search)
                                    .small()
                                    .text_color(theme.muted_foreground),
                            )
                            .cleanable(true),
                    ),
            )
            .child(
                div()
                    .px_3()
                    .pb_1()
                    .flex_none()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(if s.running {
                        "Searching…".to_string()
                    } else if let Some(e) = &s.error {
                        format!("Search failed: {e}")
                    } else if s.query.trim().is_empty() {
                        "Every word must match; the last may be a prefix.".to_string()
                    } else if s.hits.is_empty() {
                        "No messages match.".to_string()
                    } else {
                        format!("{} results, best first", s.hits.len())
                    }),
            )
            .child(
                div().flex_1().min_h_0().child(
                    v_flex()
                        .id("search-scroll")
                        .w_full()
                        .children(s.hits.iter().enumerate().map(|(i, h)| {
                            let this = this.clone();
                            let (channel, id) = (h.channel.clone(), h.id.clone());
                            v_flex()
                                .id(SharedString::from(format!("hit-{i}")))
                                .min_w_0()
                                .overflow_hidden()
                                .mx_1()
                                .px_2()
                                .py_1p5()
                                .gap_0p5()
                                .rounded(theme.radius)
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.sidebar_accent.opacity(0.6)))
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .text_xs()
                                        .child(div().text_color(theme.muted_foreground).child(
                                            if store::dm_parties(&h.channel).is_some() {
                                                store::display_name(&h.channel, &self.user)
                                            } else {
                                                format!("#{}", h.channel)
                                            },
                                        ))
                                        .child(
                                            div()
                                                .text_color(icons::agent_color(&h.agent, cx))
                                                .child(h.agent.clone()),
                                        )
                                        .child(div().flex_1())
                                        .children(h.ts.map(|t| {
                                            div()
                                                .text_color(theme.muted_foreground)
                                                .child(rows::when(t, now))
                                        })),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .text_sm()
                                        .line_clamp(3)
                                        .child(store::preview_lines(&h.body, 240)),
                                )
                                .on_click(move |_, window, cx| {
                                    let _ = this.update(cx, |this, cx| {
                                        this.open_message(&channel, &id, window, cx)
                                    });
                                })
                        }))
                        .overflow_y_scrollbar(),
                ),
            )
    }
}
