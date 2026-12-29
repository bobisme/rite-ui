//! rite-ui: a desktop GUI for rite, the chat log AI coding agents
//! coordinate over.
//!
//! Usage: `rite-ui [CHANNEL] [--light|--dark] [--data-dir DIR]`. It reads the
//! same store as `rite` (`RITE_DATA_DIR`, else `~/.local/share/rite`) and
//! sends as `$USER`, like `rite ui`.

mod app;
mod icons;
mod rows;
mod settings;
mod store;
mod theme;
#[cfg(test)]
mod ui_tests;

use gpui_kit::component::Root;
use gpui_kit::*;

const USAGE: &str = "usage: rite-ui [CHANNEL] [--light|--dark] [--data-dir DIR]";

/// One for the UI thread, and one for background work.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
const MALLOC_ARENAS: libc::c_int = 2;

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("RITE_UI_LOG")
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .with_writer(std::io::stderr)
        .init();

    let args: Vec<String> = std::env::args().skip(1).collect();
    // A message sent here hands its hooks, pushes and auto-commit to a
    // detached child running this same binary as `post-effects`, the way
    // `rite send` and `rite ui` do. Run it and exit.
    if let Some(code) = post_effects(&args) {
        std::process::exit(code);
    }

    let mut start = app::StartOptions {
        open: std::env::var("RITE_UI_OPEN").ok(),
        quiet: std::env::var_os("RITE_UI_QUIET").is_some(),
        ..Default::default()
    };
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--light" => start.appearance = theme::Appearance::Light,
            "--dark" => start.appearance = theme::Appearance::Dark,
            "--data-dir" => match args.next() {
                // SAFETY: still single-threaded; nothing has read the env yet.
                Some(dir) => unsafe { std::env::set_var("RITE_DATA_DIR", dir) },
                None => {
                    eprintln!("rite-ui: --data-dir needs a directory\n{USAGE}");
                    std::process::exit(2);
                }
            },
            "-h" | "--help" => {
                println!("{USAGE}");
                return;
            }
            "-V" | "--version" => {
                println!("rite-ui {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            other if other.starts_with('-') => {
                eprintln!("rite-ui: unknown option {other}\n{USAGE}");
                std::process::exit(2);
            }
            other => start.channel = Some(other.to_string()),
        }
    }

    let env = rite::env::Env::from_process();
    if let Err(e) = env.paths.ensure_data_dir() {
        eprintln!("rite-ui: {e:#}");
        std::process::exit(1);
    }
    limit_malloc_arenas();
    let settings = settings::Settings::load();
    application().with_assets(icons::AppAssets).run(move |cx| {
        init(cx);
        theme::set_zoom(settings.zoom.unwrap_or(1.), cx);
        cx.set_global(settings);
        theme::apply(start.appearance, None, cx);
        app::bind_keys(cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1440.), px(900.)),
                cx,
            ))),
            titlebar: Some(TitlebarOptions {
                title: Some("rite".into()),
                ..Default::default()
            }),
            app_id: Some("rite-ui".into()),
            ..Default::default()
        };
        let appearance = start.appearance;
        open_window(options, cx, move |window, cx| {
            // Before a window exists the system appearance reads as light.
            theme::apply(appearance, Some(window), cx);
            let view = cx.new(|cx| app::RiteApp::new(env, start, window, cx));
            cx.new(|cx| Root::new(view, window, cx))
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

/// Make every thread share two malloc arenas. GPUI runs background work on
/// one thread per core, and glibc would give each its own arena, which keeps
/// the memory freed after parsing a large log. On 64 cores, re-reading a 21 MB
/// claims log left about 53 MB behind on every thread.
fn limit_malloc_arenas() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: mallopt only sets an allocator parameter. It runs before GPUI
    // starts its threads.
    if unsafe { libc::mallopt(libc::M_ARENA_MAX, MALLOC_ARENAS) } == 0 {
        tracing::warn!("could not limit malloc arenas; memory use may grow");
    }
}

/// `[--agent NAME] post-effects --channel C --id ID [--no-hooks]`: apply a
/// sent message's follow-on effects. `None` when `args` is anything else.
fn post_effects(args: &[String]) -> Option<i32> {
    let pos = args.iter().position(|a| a == "post-effects")?;
    let mut agent = None;
    let mut channel = None;
    let mut id = None;
    let mut no_hooks = false;
    let mut it = args.iter().enumerate();
    while let Some((i, a)) = it.next() {
        match a.as_str() {
            "--agent" if i < pos => agent = it.next().map(|(_, v)| v.clone()),
            "--channel" => channel = it.next().map(|(_, v)| v.clone()),
            "--id" => id = it.next().map(|(_, v)| v.clone()),
            "--no-hooks" => no_hooks = true,
            _ => {}
        }
    }
    let (Some(channel), Some(id)) = (channel, id) else {
        eprintln!("rite-ui post-effects: --channel and --id are required");
        return Some(2);
    };
    let mut env = rite::env::Env::from_process();
    if let Some(agent) = agent {
        env = env.with_identity(rite::core::identity::Identity::named(agent));
    }
    match rite::post::run_effects(&env, &channel, &id, no_hooks) {
        Ok(()) => Some(0),
        Err(e) => {
            eprintln!("rite-ui post-effects: {e:#}");
            Some(1)
        }
    }
}
