//! The open channel: its header, the message transcript and the composer.

use super::sidebar::transcript_avatar;
use super::{
    CancelReply, PageDown, PageUp, PanelTab, ReplyLast, RiteApp, ScrollBottom, ScrollDown,
    ScrollTop, ScrollUp, ShowAgents, ShowClaims,
};
use crate::icons::{self, Lucide};
use crate::rows::{self, Row};
use crate::store;
use crate::theme::{self, u};
use gpui_kit::base::{Disableable as _, Selectable as _};
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::Textarea,
    menu::{ContextMenuExt as _, PopupMenuItem},
    message_scroller::MessageScroller,
    text::TextView,
    tooltip::Tooltip,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rite::core::message::{AttachmentContent, Message};

/// Avatar size in the transcript; the content column lines up after it.
const AVATAR: f32 = 34.;

/// A click on a link inside a message body. Dispatched as an action since
/// the markdown view's handler must be `Send`.
#[derive(Clone, PartialEq, Debug, gpui_kit::Action)]
#[action(namespace = rite_ui, no_json)]
pub struct OpenLink(pub String);

impl RiteApp {
    pub(super) fn render_transcript(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme().clone();
        let body =
            if self.current.is_none() {
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(theme.muted_foreground)
                    .child("No channel open")
                    .into_any_element()
            } else if self.rows.is_empty() {
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(theme.muted_foreground)
                    .child(if self.messages.is_empty() {
                        "No messages yet. Say hello."
                    } else {
                        "Only system messages here (Ctrl+H shows them)."
                    })
                    .into_any_element()
            } else {
                let this = cx.entity().downgrade();
                MessageScroller::new("transcript", self.scroller.clone(), move |ix, _, cx| {
                    match this.upgrade() {
                        Some(app) => app.read(cx).render_row(ix, &this, cx),
                        None => div().into_any_element(),
                    }
                })
                .with_bottom_fade(theme.background)
                .with_row_style(StyleRefinement::default().pb_0())
                .flex_1()
                .min_h_0()
                .into_any_element()
            };

        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .on_action(cx.listener(|this, a: &OpenLink, w, cx| this.handle_link(&a.0, w, cx)))
            .child(self.render_header(window, cx))
            .child(
                v_flex()
                    .id("transcript-area")
                    .flex_1()
                    .min_h_0()
                    .track_focus(&self.transcript_focus)
                    .key_context(super::TRANSCRIPT_CONTEXT)
                    .on_action(cx.listener(|this, _: &ScrollUp, _, cx| this.scroll_rows(-1, cx)))
                    .on_action(cx.listener(|this, _: &ScrollDown, _, cx| this.scroll_rows(1, cx)))
                    .on_action(cx.listener(|this, _: &PageUp, _, cx| this.scroll_rows(-8, cx)))
                    .on_action(cx.listener(|this, _: &PageDown, _, cx| this.scroll_rows(8, cx)))
                    .on_action(cx.listener(|this, _: &ScrollTop, _, cx| {
                        if this.start > 0 {
                            this.start = 0;
                            this.rebuild_rows(true, cx);
                        }
                        this.scroller.update(cx, |s, cx| s.scroll_to_item(0, cx));
                    }))
                    .on_action(cx.listener(|this, _: &ScrollBottom, _, cx| {
                        this.scroller.update(cx, |s, cx| s.scroll_to_end(cx));
                    }))
                    .on_action(cx.listener(|this, _: &ReplyLast, w, cx| this.reply_last(w, cx)))
                    .on_action(cx.listener(|this, _: &CancelReply, _, cx| this.cancel_reply(cx)))
                    .on_action(cx.listener(|this, _: &ShowAgents, _, cx| {
                        this.show_panel(PanelTab::Agents, cx)
                    }))
                    .on_action(cx.listener(|this, _: &ShowClaims, _, cx| {
                        this.show_panel(PanelTab::Claims, cx)
                    }))
                    .child(body),
            )
            .when(self.current.is_some(), |d| {
                d.child(self.render_composer(cx))
            })
    }

    fn render_header(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let Some(cur) = self.current.clone() else {
            return h_flex()
                .h(u(52.))
                .flex_none()
                .border_b_1()
                .border_color(theme.border);
        };
        let dm = store::dm_parties(&cur);
        let title = store::display_name(&cur, &self.user);
        let subtitle = match &dm {
            Some((a, b)) => format!("Direct messages between {a} and {b}"),
            None => {
                let chat = self.messages.iter().filter(|m| store::is_chat(m)).count();
                let people: std::collections::HashSet<&str> =
                    self.messages.iter().map(|m| m.agent.as_str()).collect();
                format!("{chat} messages from {} senders", people.len())
            }
        };
        let panel_open = self.panel_open(cx);
        h_flex()
            .h(u(52.))
            .flex_none()
            .px_4()
            .gap_3()
            .items_center()
            .border_b_1()
            .border_color(theme.border)
            .when(self.sidebar_collapsed_now, |d| {
                d.child(
                    Button::new("expand-sidebar")
                        .ghost()
                        .small()
                        .icon(IconName::PanelLeft)
                        .tooltip("Show sidebar (Ctrl+B)")
                        .on_click(cx.listener(|this, _, w, cx| this.toggle_sidebar(w, cx))),
                )
            })
            .child(
                Icon::new(if dm.is_some() {
                    Lucide::AtSign
                } else {
                    Lucide::Hash
                })
                .text_color(theme.muted_foreground),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_base().truncate().child(title))
                    .child(
                        div()
                            .text_xs()
                            .truncate()
                            .text_color(theme.muted_foreground)
                            .child(subtitle),
                    ),
            )
            .child(
                Button::new("toggle-system")
                    .ghost()
                    .small()
                    .icon(Lucide::Zap)
                    .selected(self.show_system)
                    .tooltip(if self.show_system {
                        "Hide system messages (Ctrl+H)"
                    } else {
                        "Show system messages (Ctrl+H)"
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_system(cx))),
            )
            .child(
                Button::new("open-search")
                    .ghost()
                    .small()
                    .icon(IconName::Search)
                    .tooltip("Search messages (Ctrl+F)")
                    .on_click(cx.listener(|this, _, w, cx| {
                        this.show_panel(PanelTab::Search, cx);
                        this.search_input.update(cx, |s, cx| s.focus(w, cx));
                    })),
            )
            .child(
                Button::new("toggle-panel")
                    .ghost()
                    .small()
                    .icon(Lucide::Users)
                    .selected(panel_open)
                    .tooltip("Agents and claims (Ctrl+I)")
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.set_panel_open(!panel_open, cx)),
                    ),
            )
    }

    /// One transcript row. Called by the virtual list with the app read.
    fn render_row(&self, ix: usize, this: &WeakEntity<Self>, cx: &App) -> AnyElement {
        let theme = cx.theme();
        match self.rows.get(ix) {
            None => div().into_any_element(),
            Some(Row::Older { hidden }) => {
                let this = this.clone();
                h_flex()
                    .w_full()
                    .justify_center()
                    .py_3()
                    .child(
                        Button::new("show-older")
                            .ghost()
                            .small()
                            .icon(IconName::ChevronUp)
                            .label(format!("Show older messages ({hidden} more)"))
                            .on_click(move |_, _, cx| {
                                let _ = this.update(cx, |this, cx| this.show_older(cx));
                            }),
                    )
                    .into_any_element()
            }
            Some(Row::Day(day)) => {
                let today = chrono::Local::now().date_naive();
                let line = || div().flex_1().h_px().bg(theme.border);
                h_flex()
                    .w_full()
                    .px_5()
                    .pt_4()
                    .pb_1()
                    .gap_3()
                    .items_center()
                    .child(line())
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(rows::day_label(*day, today)),
                    )
                    .child(line())
                    .into_any_element()
            }
            Some(Row::New) => h_flex()
                .w_full()
                .px_5()
                .py_1()
                .gap_2()
                .items_center()
                .child(div().flex_1().h_px().bg(theme.red))
                .child(div().text_xs().text_color(theme.red).child("New"))
                .into_any_element(),
            Some(Row::Msg { ix: mix, compact }) => match self.messages.get(*mix) {
                Some(m) if m.meta.is_some() => self.render_meta(m, cx),
                Some(m) => self.render_message(m, *compact, this, cx),
                None => div().into_any_element(),
            },
        }
    }

    /// A claim, release or system record: one quiet line.
    fn render_meta(&self, m: &Message, cx: &App) -> AnyElement {
        use rite::core::message::MessageMeta;
        let theme = cx.theme();
        let icon = match &m.meta {
            Some(MessageMeta::Claim { .. } | MessageMeta::ClaimExtended { .. }) => Lucide::Lock,
            Some(MessageMeta::Release { .. }) => Lucide::Link,
            _ => Lucide::Zap,
        };
        let flash = self.flash.is_some_and(|(id, _)| id == m.id);
        h_flex()
            .w_full()
            .px_5()
            .py(u(2.))
            .gap_3()
            .items_center()
            .text_xs()
            .text_color(theme.muted_foreground)
            .when(flash, |d| d.bg(theme.blue.opacity(0.15)))
            .child(
                div()
                    .w(u(AVATAR))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .child(Icon::new(icon).xsmall()),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(icons::agent_color(&m.agent, cx).opacity(0.8))
                    .child(m.agent.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(store::describe_meta(m).unwrap_or_default()),
            )
            .child(div().flex_none().child(rows::clock(m.ts)))
            .into_any_element()
    }

    fn render_message(
        &self,
        m: &Message,
        compact: bool,
        this: &WeakEntity<Self>,
        cx: &App,
    ) -> AnyElement {
        let theme = cx.theme();
        let id = m.id;
        let flash = self.flash.is_some_and(|(f, _)| f == id);
        let replying = self.reply_to.as_ref().is_some_and(|r| r.id == id);
        let parent = m.parent_id();
        let group = SharedString::from(format!("msg-{id}"));
        let full_time =
            m.ts.with_timezone(&chrono::Local)
                .format("%A, %B %-d %Y at %H:%M:%S")
                .to_string();

        let header = (!compact).then(|| {
            let agent = m.agent.clone();
            let this = this.clone();
            h_flex()
                .gap_2()
                .items_center()
                .min_w_0()
                .child(
                    div()
                        .id(SharedString::from(format!("who-{id}")))
                        .flex_none()
                        .text_color(icons::agent_color(&m.agent, cx))
                        .cursor_pointer()
                        .hover(|s| s.underline())
                        .child(m.agent.clone())
                        .on_click(move |_, _, cx| {
                            let agent = agent.clone();
                            let _ = this.update(cx, |this, cx| this.focus_agent(agent, cx));
                        }),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("time-{id}")))
                        .flex_none()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(rows::clock(m.ts))
                        .tooltip({
                            let full = full_time.clone();
                            move |window, cx| Tooltip::new(full.clone()).build(window, cx)
                        }),
                )
                .children(
                    m.labels
                        .iter()
                        .map(|l| icons::label_tag(l, cx).child(l.clone())),
                )
        });

        let reply_line = parent.map(|pid| {
            let parent_msg = self.by_id.get(&pid).and_then(|&i| self.messages.get(i));
            let (who, text) = match parent_msg {
                Some(p) => (p.agent.clone(), store::preview(&p.body, 90)),
                None => (String::new(), "a message that is not loaded".to_string()),
            };
            let this = this.clone();
            h_flex()
                .id(SharedString::from(format!("parent-{id}")))
                .gap_1p5()
                .items_center()
                .min_w_0()
                .text_xs()
                .text_color(theme.muted_foreground)
                .cursor_pointer()
                .hover(|s| s.text_color(theme.foreground))
                .child(Icon::new(Lucide::CornerDownRight).xsmall())
                .when(!who.is_empty(), |d| {
                    d.child(
                        div()
                            .flex_none()
                            .text_color(icons::agent_color(&who, cx))
                            .child(who.clone()),
                    )
                })
                .child(div().min_w_0().truncate().child(text))
                .when(parent_msg.is_some(), |d| {
                    d.on_click(move |_, _, cx| {
                        let _ = this.update(cx, |this, cx| this.jump_to(pid, cx));
                    })
                })
        });

        let replies = self.replies.get(&id).cloned().unwrap_or_default();
        let replies_line = (!replies.is_empty()).then(|| {
            let last = replies.last().copied();
            let this = this.clone();
            let n = replies.len();
            div()
                .id(SharedString::from(format!("replies-{id}")))
                .text_xs()
                .text_color(theme.blue)
                .cursor_pointer()
                .hover(|s| s.underline())
                .child(if n == 1 {
                    "1 reply".to_string()
                } else {
                    format!("{n} replies")
                })
                .on_click(move |_, _, cx| {
                    if let Some(rid) = last.and_then(|i| {
                        this.upgrade()
                            .and_then(|a| a.read(cx).messages.get(i).map(|m| m.id))
                    }) {
                        let _ = this.update(cx, |this, cx| this.jump_to(rid, cx));
                    }
                })
        });

        let body = TextView::markdown(
            SharedString::from(format!("body-{id}")),
            store::linkify(&m.body, &self.channel_names),
        )
        .selectable(true)
        .on_link_click(|url, _, window, cx| {
            window.dispatch_action(Box::new(OpenLink(url.to_string())), cx);
        });

        let attachments = (!m.attachments.is_empty()).then(|| {
            h_flex()
                .flex_wrap()
                .gap_2()
                .pt_1()
                .children(m.attachments.iter().enumerate().map(|(i, a)| {
                    let (icon, missing) = match &a.content {
                        AttachmentContent::Url { .. } => (Icon::new(IconName::Globe), false),
                        AttachmentContent::Inline { .. } => (Icon::new(IconName::FileText), false),
                        _ => (Icon::new(Lucide::Paperclip), !a.is_available()),
                    };
                    let content = a.content.clone();
                    let name = a.name.clone();
                    Button::new(SharedString::from(format!("att-{id}-{i}")))
                        .outline()
                        .xsmall()
                        .icon(icon)
                        .label(if missing {
                            format!("{} (missing)", a.name)
                        } else {
                            a.name.clone()
                        })
                        .on_click(move |_, window, cx| open_attachment(&name, &content, window, cx))
                }))
        });

        let actions = {
            let (t1, t2, t3) = (this.clone(), this.clone(), this.clone());
            let body = m.body.clone();
            h_flex()
                .absolute()
                .top(u(-10.))
                .right(u(16.))
                .p_0p5()
                .gap_0p5()
                .rounded(theme.radius)
                .border_1()
                .border_color(theme.border)
                .bg(theme.popover)
                .shadow_sm()
                .invisible()
                .group_hover(group.clone(), |s| s.visible())
                .child(
                    Button::new(SharedString::from(format!("reply-{id}")))
                        .ghost()
                        .xsmall()
                        .icon(Lucide::Reply)
                        .tooltip("Reply")
                        .on_click(move |_, w, cx| {
                            let _ = t1.update(cx, |this, cx| this.reply(id, w, cx));
                        }),
                )
                .child(
                    Button::new(SharedString::from(format!("copy-{id}")))
                        .ghost()
                        .xsmall()
                        .icon(IconName::Copy)
                        .tooltip("Copy text")
                        .on_click(move |_, w, cx| {
                            let body = body.clone();
                            let _ = t2.update(cx, |this, cx| this.copy(body, "message", w, cx));
                        }),
                )
                .child(
                    Button::new(SharedString::from(format!("copyid-{id}")))
                        .ghost()
                        .xsmall()
                        .icon(IconName::Ellipsis)
                        .tooltip("Copy id")
                        .on_click(move |_, w, cx| {
                            let _ = t3.update(cx, |this, cx| {
                                this.copy(id.to_string(), "message id", w, cx)
                            });
                        }),
                )
        };

        let menu_this = this.clone();
        let menu_body = m.body.clone();
        let menu_agent = m.agent.clone();
        let bg = if flash {
            Some(theme.blue.opacity(0.16))
        } else if replying {
            Some(theme.blue.opacity(0.08))
        } else if store::mentions_user(m, &self.user) && !store::is_dm_with(&m.channel, &self.user)
        {
            Some(theme.yellow.opacity(0.07))
        } else {
            None
        };
        let hover_bg = theme.muted.opacity(0.35);
        div()
            .id(SharedString::from(format!("row-{id}")))
            .group(group)
            .relative()
            .w_full()
            .px_5()
            .when(compact, |d| d.py(u(1.)))
            .when(!compact, |d| d.pt(u(8.)).pb(u(2.)))
            .when_some(bg, |d, bg| d.bg(bg))
            .when(bg.is_none(), |d| d.hover(move |s| s.bg(hover_bg)))
            .child(
                h_flex()
                    .items_start()
                    .gap_3()
                    .child(if compact {
                        div()
                            .w(u(AVATAR))
                            .flex_none()
                            .pt(u(2.))
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .invisible()
                            .group_hover(SharedString::from(format!("msg-{id}")), |s| s.visible())
                            .flex()
                            .justify_center()
                            .child(rows::clock(m.ts))
                    } else {
                        transcript_avatar(&m.agent, AVATAR, cx).mt(u(2.))
                    })
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .children(header)
                            .children(reply_line)
                            .child(body)
                            .children(attachments)
                            .children(replies_line),
                    ),
            )
            .child(actions)
            .context_menu(move |menu, _, _| {
                let (t1, t2, t3, t4, t5) = (
                    menu_this.clone(),
                    menu_this.clone(),
                    menu_this.clone(),
                    menu_this.clone(),
                    menu_this.clone(),
                );
                let body = menu_body.clone();
                let agent = menu_agent.clone();
                let agent2 = menu_agent.clone();
                let link = format!("rite messages get {id}");
                menu.item(PopupMenuItem::new("Reply").icon(Lucide::Reply).on_click(
                    move |_, w, cx| {
                        let _ = t1.update(cx, |this, cx| this.reply(id, w, cx));
                    },
                ))
                .item(
                    PopupMenuItem::new("Copy text")
                        .icon(IconName::Copy)
                        .on_click(move |_, w, cx| {
                            let body = body.clone();
                            let _ = t2.update(cx, |this, cx| this.copy(body, "message", w, cx));
                        }),
                )
                .item(PopupMenuItem::new("Copy id").on_click(move |_, w, cx| {
                    let _ = t3.update(cx, |this, cx| {
                        this.copy(id.to_string(), "message id", w, cx)
                    });
                }))
                .item(
                    PopupMenuItem::new("Copy `rite messages get` command").on_click(
                        move |_, w, cx| {
                            let link = link.clone();
                            let _ = t5.update(cx, |this, cx| this.copy(link, "command", w, cx));
                        },
                    ),
                )
                .separator()
                .item(
                    PopupMenuItem::new(format!("About {agent}"))
                        .icon(Lucide::Users)
                        .on_click(move |_, _, cx| {
                            let agent = agent2.clone();
                            let _ = t4.update(cx, |this, cx| this.focus_agent(agent, cx));
                        }),
                )
            })
            .into_any_element()
    }

    fn render_composer(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let has_text = !self.composer.read(cx).value().trim().is_empty();
        let reply = self.reply_to.clone().map(|r| {
            let rid = r.id;
            h_flex()
                .gap_2()
                .items_center()
                .px_3()
                .py_1()
                .rounded_t(theme.radius)
                .border_1()
                .border_b_0()
                .border_color(theme.border)
                .bg(theme.muted.opacity(0.5))
                .text_xs()
                .child(
                    Icon::new(Lucide::Reply)
                        .xsmall()
                        .text_color(theme.muted_foreground),
                )
                .child(
                    div()
                        .text_color(theme.muted_foreground)
                        .child("Replying to"),
                )
                .child(
                    div()
                        .text_color(icons::agent_color(&r.agent, cx))
                        .child(r.agent.clone()),
                )
                .child(
                    div()
                        .id("reply-preview")
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(theme.muted_foreground)
                        .cursor_pointer()
                        .child(store::preview(&r.body, 120))
                        .on_click(cx.listener(move |this, _, _, cx| this.jump_to(rid, cx))),
                )
                .child(
                    Button::new("cancel-reply")
                        .ghost()
                        .xsmall()
                        .icon(Lucide::X)
                        .tooltip("Cancel reply (Esc)")
                        .on_click(cx.listener(|this, _, _, cx| this.cancel_reply(cx))),
                )
        });
        v_flex()
            .flex_none()
            .px_5()
            .pt_1()
            .pb_3()
            .key_context(super::COMPOSER_CONTEXT)
            .children(reply)
            .child(
                h_flex()
                    .items_end()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Textarea::new(&self.composer)),
                    )
                    .child(
                        Button::new("send")
                            .primary()
                            .icon(Lucide::SendHorizontal)
                            .disabled(!has_text)
                            .tooltip("Send (Enter)")
                            .on_click(cx.listener(|this, _, w, cx| this.send(w, cx))),
                    ),
            )
            .child(
                h_flex()
                    .pt_1()
                    .gap_3()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("Enter to send, Shift+Enter for a new line, Markdown works")
                    .child(div().flex_1())
                    .child(format!("Sending as {} (labeled human)", self.user)),
            )
    }
}

/// Open an attachment: files and URLs with the system, inline content in a
/// dialog.
fn open_attachment(name: &str, content: &AttachmentContent, window: &mut Window, cx: &mut App) {
    match content {
        AttachmentContent::Url { url } => cx.open_url(url),
        AttachmentContent::File { path } => {
            if std::path::Path::new(path).exists() {
                cx.open_url(&format!("file://{path}"));
            } else {
                window.push_notification(
                    gpui_kit::component::notification::Notification::warning(format!(
                        "{path} is not on this machine"
                    )),
                    cx,
                );
            }
        }
        AttachmentContent::Inline { content, language } => {
            let md = format!(
                "```{}\n{}\n```",
                language.clone().unwrap_or_default(),
                content
            );
            let name = name.to_string();
            window.open_dialog(cx, move |dialog, _, cx| {
                dialog.title(name.clone()).w(theme::zpx(820., cx)).child(
                    div()
                        .id("inline-attachment")
                        .max_h(theme::zpx(600., cx))
                        .overflow_y_scroll()
                        .child(
                            TextView::markdown("inline-attachment-md", md.clone()).selectable(true),
                        ),
                )
            });
        }
        AttachmentContent::Unknown(_) => {}
    }
}
