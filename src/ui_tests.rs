//! Headless UI tests: real key presses and text input against `RiteApp`,
//! checked against what lands in the rite store.

use crate::app::{self, RiteApp, StartOptions};
use crate::rows::Row;
use crate::store;
use chrono::Utc;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Entity, TestAppContext, WindowHandle, px, size};
use rite::core::message::{Attachment, Message};
use rite::env::{Clock, Env, Identity};
use std::time::Duration;
use ulid::Ulid;

fn setup() -> (tempfile::TempDir, Env) {
    let dir = tempfile::tempdir().expect("tempdir");
    let env = Env::new(Clock::System, dir.path()).with_identity(Identity {
        user: Some("tester".into()),
        ..Identity::default()
    });
    env.paths.ensure_data_dir().unwrap();
    (dir, env)
}

fn msg(agent: &str, channel: &str, body: &str) -> Message {
    let mut m = Message::new(agent, channel, body, Utc::now(), Ulid::new());
    m.mentions = body
        .split_whitespace()
        .filter_map(|w| w.strip_prefix('@'))
        .map(|w| {
            w.trim_end_matches(|c: char| !c.is_alphanumeric())
                .to_string()
        })
        .collect();
    m
}

/// Append records the way another agent would.
fn post(env: &Env, m: &Message) {
    use std::io::Write as _;
    let path = env.paths.channel_path(&m.channel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap();
    writeln!(f, "{}", serde_json::to_string(m).unwrap()).unwrap();
}

fn open_app(
    cx: &mut TestAppContext,
    env: Env,
    channel: Option<&str>,
) -> (WindowHandle<Root>, Entity<RiteApp>) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_reduce_motion(true);
        app::bind_keys(cx);
    });
    let mut content = None;
    let channel = channel.map(str::to_string);
    let handle = cx.open_window(size(px(1400.), px(900.)), |window, cx| {
        let start = StartOptions {
            channel,
            quiet: true,
            ..Default::default()
        };
        let view = cx.new(|cx| RiteApp::new(env, start, window, cx));
        content = Some(view.clone());
        Root::new(view, window, cx)
    });
    let view = content.unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| window.render_frame(cx))
        .unwrap();
    assert!(
        !view.read_with(cx, |v, _| v.test_loading()),
        "unread loaded"
    );
    (handle, view)
}

fn press(cx: &mut TestAppContext, h: WindowHandle<Root>, keys: &[&str]) {
    for k in keys {
        cx.update_window(h.into(), |_, window, cx| window.press(k, cx))
            .unwrap();
        cx.run_until_parked();
    }
}

fn type_text(cx: &mut TestAppContext, h: WindowHandle<Root>, text: &str) {
    cx.update_window(h.into(), |_, window, cx| window.input(text, cx))
        .unwrap();
    cx.run_until_parked();
}

fn poll(cx: &mut TestAppContext, view: &Entity<RiteApp>) {
    view.update(cx, |v, cx| v.test_poll(cx));
    cx.run_until_parked();
}

#[gpui_kit::test]
async fn local_image_attachments_show_previews_and_fit_the_viewer(cx: &mut TestAppContext) {
    let (dir, env) = setup();
    let image = dir.path().join("cached-image");
    std::fs::write(
        &image,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="40"><rect width="80" height="40" fill="red"/></svg>"#,
    )
    .unwrap();
    let portrait = dir.path().join("portrait.svg");
    std::fs::write(
        &portrait,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="600" height="1200"><rect width="600" height="1200" fill="red"/></svg>"#,
    )
    .unwrap();
    let broken = dir.path().join("broken.png");
    std::fs::write(&broken, b"not an image").unwrap();
    let missing = dir.path().join("missing.png");
    let message = msg("alice", "general", "See attached").with_attachments(vec![
        Attachment::file("Picture.SVG", image.to_str().unwrap()),
        Attachment::file("Damaged image", broken.to_str().unwrap()),
        Attachment::file("missing.png", missing.to_str().unwrap()),
        Attachment::url("remote.png", "https://example.com/remote.png"),
        Attachment::file("portrait.svg", portrait.to_str().unwrap()),
    ]);
    post(&env, &message);
    let (h, _) = open_app(cx, env, None);

    cx.run_until_parked();
    cx.update_window(h.into(), |_, window, cx| {
        window.render_frame(cx);
        let id = message.id;
        let preview = window.find(format!("att-{id}-0-preview")).bounds();
        let filename = window.find(format!("att-{id}-0")).bounds();
        assert!(preview.size.height > px(0.));
        assert!(preview.bottom() <= filename.top());
        assert!(
            window
                .within(format!("att-{id}-0-preview"))
                .try_find("preview-unavailable")
                .is_none()
        );
        window
            .within(format!("att-{id}-1-preview"))
            .find("preview-unavailable");
        assert!(window.try_find(format!("att-{id}-2-preview")).is_none());
        assert!(window.try_find(format!("att-{id}-3-preview")).is_none());
        window.find(format!("att-{id}-2"));
        window.find(format!("att-{id}-3"));
    })
    .unwrap();

    let id = message.id;
    for target in [format!("att-{id}-0-preview"), format!("att-{id}-0")] {
        cx.update_window(h.into(), |_, window, cx| window.click(target, cx))
            .unwrap();
        cx.run_until_parked();
        cx.update_window(h.into(), |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                window.find("attachment-image").bounds().size,
                size(px(80.), px(40.))
            );
            assert!(window.find("surface").bounds().size.width < px(160.));
            window.press("escape", cx);
            assert!(window.try_find("attachment-image").is_none());
        })
        .unwrap();
    }

    cx.update_window(h.into(), |_, window, cx| {
        window.click(format!("att-{id}-4-preview"), cx)
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(h.into(), |_, window, cx| {
        window.render_frame(cx);
        let viewer = window.find("attachment-image").bounds().size;
        assert!(viewer.width > px(200.));
        assert!(viewer.height < window.viewport_size().height);
        assert!((viewer.height - viewer.width * 2.).abs() <= px(2.));
    })
    .unwrap();
}

#[gpui_kit::test]
async fn opens_general_and_sends_as_the_user(cx: &mut TestAppContext) {
    let (_dir, env) = setup();
    post(&env, &msg("alice", "general", "hello from alice"));
    post(&env, &msg("alice", "zeta", "elsewhere"));
    let (h, view) = open_app(cx, env.clone(), None);

    assert_eq!(
        view.read_with(cx, |v, _| v.test_current()),
        Some("general".into())
    );
    assert_eq!(view.read_with(cx, |v, _| v.test_messages().len()), 1);

    // The composer is focused on open: type and press Enter.
    type_text(cx, h, "hi alice");
    press(cx, h, &["enter"]);
    let all = store::read_all(&env, "general").unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all[1].body, "hi alice");
    assert_eq!(all[1].agent, "tester");
    assert_eq!(all[1].labels, ["human"]);
    assert_eq!(
        view.read_with(cx, |v, _| v.test_messages().len()),
        2,
        "the transcript shows it at once"
    );

    // Shift+Enter is a new line, not a send.
    type_text(cx, h, "line one");
    press(cx, h, &["shift-enter"]);
    type_text(cx, h, "line two");
    press(cx, h, &["enter"]);
    let all = store::read_all(&env, "general").unwrap();
    assert_eq!(all.last().unwrap().body, "line one\nline two");
}

#[gpui_kit::test]
async fn reply_to_the_last_message(cx: &mut TestAppContext) {
    let (_dir, env) = setup();
    let first = msg("alice", "general", "question?");
    post(&env, &first);
    let (h, view) = open_app(cx, env.clone(), None);

    // Esc leaves the composer; r replies to the last message.
    press(cx, h, &["escape", "r"]);
    assert_eq!(view.read_with(cx, |v, _| v.test_reply_to()), Some(first.id));
    type_text(cx, h, "answer");
    press(cx, h, &["enter"]);
    let all = store::read_all(&env, "general").unwrap();
    assert_eq!(all[1].parent_id(), Some(first.id));
    assert_eq!(view.read_with(cx, |v, _| v.test_reply_to()), None);

    // Esc in the composer cancels a pending reply before leaving it.
    press(cx, h, &["escape", "r"]);
    assert!(view.read_with(cx, |v, _| v.test_reply_to()).is_some());
    press(cx, h, &["i", "escape"]);
    assert_eq!(view.read_with(cx, |v, _| v.test_reply_to()), None);
}

#[gpui_kit::test]
async fn unread_counts_mentions_and_the_new_line(cx: &mut TestAppContext) {
    let (_dir, env) = setup();
    post(&env, &msg("alice", "general", "start"));
    post(&env, &msg("alice", "backend", "old news"));
    let (h, view) = open_app(cx, env.clone(), None);
    assert_eq!(view.read_with(cx, |v, _| v.test_unread("backend").count), 0);

    // Others post in a background channel.
    post(&env, &msg("bob", "backend", "build is green"));
    let ping = msg("carol", "backend", "@tester can you look?");
    post(&env, &ping);
    // Hook chatter and our own messages never count.
    let mut sys = msg("hooks", "backend", "hook fired");
    sys.meta = Some(rite::core::message::MessageMeta::System {
        event: rite::core::message::SystemEvent::AgentRegistered,
    });
    post(&env, &sys);
    post(&env, &msg("tester", "backend", "me, from the CLI"));
    poll(cx, &view);
    let u = view.read_with(cx, |v, _| v.test_unread("backend"));
    assert_eq!((u.count, u.mentions), (2, 1));

    // New activity in the open channel is read at once while focused.
    post(&env, &msg("alice", "general", "more"));
    poll(cx, &view);
    assert_eq!(view.read_with(cx, |v, _| v.test_unread("general").count), 0);

    // Alt+Shift+Down jumps to the next unread channel, which clears it and
    // draws the New line above the first unread message.
    press(cx, h, &["alt-shift-down"]);
    assert_eq!(
        view.read_with(cx, |v, _| v.test_current()),
        Some("backend".into())
    );
    assert_eq!(view.read_with(cx, |v, _| v.test_unread("backend").count), 0);
    let rows = view.read_with(cx, |v, _| v.test_rows().to_vec());
    let new = rows.iter().position(|r| *r == Row::New).expect("New line");
    let after = view.read_with(cx, |v, _| match rows[new + 1] {
        Row::Msg { ix, .. } => v.test_messages()[ix].body.clone(),
        _ => String::new(),
    });
    assert_eq!(after, "build is green");

    // Reopening the app remembers what was read.
    drop(view);
    let (_h2, view2) = open_app(cx, env.clone(), Some("general"));
    assert_eq!(
        view2.read_with(cx, |v, _| v.test_unread("backend").count),
        0
    );
    assert_eq!(view2.read_with(cx, |v, _| v.test_new_from()), None);
}

#[gpui_kit::test]
async fn background_window_keeps_messages_unread(cx: &mut TestAppContext) {
    let (_dir, env) = setup();
    post(&env, &msg("alice", "general", "start"));
    let (_h, view) = open_app(cx, env.clone(), None);
    view.update(cx, |v, cx| v.test_set_active(false, cx));
    post(&env, &msg("alice", "general", "while you were away"));
    poll(cx, &view);
    assert_eq!(view.read_with(cx, |v, _| v.test_unread("general").count), 1);
    view.update(cx, |v, cx| v.test_set_active(true, cx));
    assert_eq!(view.read_with(cx, |v, _| v.test_unread("general").count), 0);
}

#[gpui_kit::test]
async fn channel_keys_and_new_channels(cx: &mut TestAppContext) {
    let (_dir, env) = setup();
    for c in ["general", "alpha", "beta"] {
        post(&env, &msg("alice", c, "hi"));
    }
    let (h, view) = open_app(cx, env.clone(), Some("#alpha"));
    assert_eq!(
        view.read_with(cx, |v, _| v.test_current()),
        Some("alpha".into())
    );
    press(cx, h, &["alt-down"]);
    assert_eq!(
        view.read_with(cx, |v, _| v.test_current()),
        Some("beta".into())
    );
    press(cx, h, &["alt-up", "alt-up"]);
    assert_eq!(
        view.read_with(cx, |v, _| v.test_current()),
        Some("general".into())
    );

    // A channel created while the app runs appears, unread from its start.
    post(&env, &msg("bob", "fresh", "first!"));
    poll(cx, &view);
    assert_eq!(view.read_with(cx, |v, _| v.test_unread("fresh").count), 1);
}

#[gpui_kit::test]
async fn ctrl_h_shows_system_messages(cx: &mut TestAppContext) {
    let (_dir, env) = setup();
    post(&env, &msg("alice", "general", "hi"));
    let mut sys = msg("hooks", "general", "hook fired");
    sys.meta = Some(rite::core::message::MessageMeta::System {
        event: rite::core::message::SystemEvent::AgentRegistered,
    });
    post(&env, &sys);
    let (h, view) = open_app(cx, env, None);
    let msgs = |cx: &mut TestAppContext| {
        view.read_with(cx, |v, _| {
            v.test_rows()
                .iter()
                .filter(|r| matches!(r, Row::Msg { .. }))
                .count()
        })
    };
    assert!(!view.read_with(cx, |v, _| v.test_show_system()));
    assert_eq!(msgs(cx), 1);
    press(cx, h, &["ctrl-h"]);
    assert_eq!(msgs(cx), 2);
    press(cx, h, &["ctrl-h"]);
    assert_eq!(msgs(cx), 1);
}

#[gpui_kit::test]
async fn search_finds_messages_across_channels(cx: &mut TestAppContext) {
    let (_dir, env) = setup();
    post(&env, &msg("alice", "general", "nothing here"));
    post(&env, &msg("bob", "backend", "the flux capacitor is warm"));
    let (h, view) = open_app(cx, env, None);
    press(cx, h, &["ctrl-f"]);
    type_text(cx, h, "flux capa");
    cx.executor().advance_clock(Duration::from_millis(400));
    cx.run_until_parked();
    let hits = view.read_with(cx, |v, _| v.test_search_hits().to_vec());
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].channel, "backend");
}

#[gpui_kit::test]
async fn mouse_reply_and_sidebar_clicks(cx: &mut TestAppContext) {
    let (_dir, env) = setup();
    let q = msg("alice", "general", "anyone?");
    post(&env, &q);
    post(&env, &msg("bob", "backend", "hi"));
    let (h, view) = open_app(cx, env.clone(), None);

    // The hover toolbar's Reply button shows on hover.
    let reply = gpui_kit::SharedString::from(format!("reply-{}", q.id));
    cx.update_window(h.into(), |_, window, cx| {
        // Point at the (still hidden) button: that hovers its row.
        let at = window.find(reply.clone()).bounds().center();
        window.dispatch_event(
            gpui_kit::PlatformInput::MouseMove(gpui_kit::MouseMoveEvent {
                position: at,
                pressed_button: None,
                modifiers: Default::default(),
            }),
            cx,
        );
        window.render_frame(cx);
        window.click(reply.clone(), cx)
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.test_reply_to()), Some(q.id));
    view.update(cx, |v, cx| v.cancel_reply(cx));

    // The right-click menu's first item is Reply too.
    cx.update_window(h.into(), |_, window, cx| {
        let at = window.find(reply.clone()).bounds().center();
        let ev = |down: bool| {
            if down {
                gpui_kit::PlatformInput::MouseDown(gpui_kit::MouseDownEvent {
                    button: gpui_kit::MouseButton::Right,
                    position: at,
                    modifiers: Default::default(),
                    click_count: 1,
                    first_mouse: false,
                })
            } else {
                gpui_kit::PlatformInput::MouseUp(gpui_kit::MouseUpEvent {
                    button: gpui_kit::MouseButton::Right,
                    position: at,
                    modifiers: Default::default(),
                    click_count: 1,
                })
            }
        };
        window.dispatch_event(ev(true), cx);
        window.dispatch_event(ev(false), cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(h.into(), |_, window, cx| {
        window.render_frame(cx);
        window.within("popup-menu").click(0usize, cx)
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.test_reply_to()), Some(q.id));

    // A sidebar channel.
    let item = gpui_kit::ElementId::NamedChild(
        std::sync::Arc::new(gpui_kit::ElementId::Name("ch-backend".into())),
        "0-0".into(),
    );
    cx.update_window(h.into(), |_, window, cx| window.click(item, cx))
        .unwrap();
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |v, _| v.test_current()),
        Some("backend".into())
    );
    assert_eq!(
        view.read_with(cx, |v, _| v.test_reply_to()),
        None,
        "switching drops the reply"
    );
}
