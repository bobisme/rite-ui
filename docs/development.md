# Developing rite-ui

rite-ui is built with [GPUI Kit](https://gpui-kit.com/). It reads and writes
the rite store through the `rite` crate, used as a library.

```sh
cargo run --release -- [CHANNEL] [--light|--dark] [--data-dir DIR]
cargo test
```

## Dependencies

`rite` is a git dependency on a release tag of
[bobisme/rite](https://github.com/bobisme/rite), with default features off,
so its OpenTelemetry exporters are not built. To move to a new rite release,
change the tag in `Cargo.toml`. To build against a local checkout while you
change both, add a patch to `.cargo/config.toml` (keep it out of commits):

```toml
[patch."https://github.com/bobisme/rite"]
rite = { path = "../rite" }
```

`Cargo.lock` started as a copy of bones-ui's, so the GPUI Kit crates match
what bones-ui builds with.

## Code

- `src/main.rs`: arguments, debug environment variables, the `post-effects`
  mode (see below) and the window.
- `src/store.rs`: everything that touches the store: the channel list, DM
  names, loading and unread counts, sending, presence (claims and statuses,
  ported from the TUI), the agent tree, search, and the link and preview
  helpers.
- `src/rows.rs`: turns messages into transcript rows (day dividers, the
  "New" line, sender grouping) and formats times.
- `src/settings.rs`: saved preferences and read positions.
- `src/app/mod.rs`: state, key bindings, polling, sending, the quick switcher
  and the help dialog.
- `src/app/{sidebar,transcript,panel}.rs`: the three panes.
- `src/icons.rs`: the Lucide icons the app adds to GPUI Kit's default set, and
  the avatar and label colors.
- `src/theme.rs`: appearance, zoom and density tweaks over GPUI Kit's default
  theme (shared with bones-ui).
- `src/ui_tests.rs`: headless GPUI Kit tests that post to a scratch store,
  press real keys and click real buttons.

## Behavior notes

- **Polling.** Every 750 ms the app lists the channel files in the background
  and reads new lines only from channels whose size or modification time
  changed. Each channel has a `ChannelFollower`, so a poll reads only the
  bytes appended since the last one.
- **Presence.** Every 3 s the app checks the claims and statuses logs. It
  reads them again only when one changed or 30 s have passed, because claims
  can expire without the log changing. An agent is online while it holds an
  `agent://` claim, like in the TUI.
- **Unread.** The last message seen in each channel is saved per store in
  `settings.json`. Only chat messages from others count; system messages do
  not. A message is a mention when it names `@USER` or is in a DM with
  `USER`. The open channel is marked read only while the window is active.
- **Loading.** A channel shows its last 400 messages, or more when that
  is needed to show every unread one. "Show older" shows 400 more.
- **Sending.** Messages are sent with `rite::cli::post::post_detached`, as
  `USER` with the `human` label. That function appends the message, then
  starts the current executable as
  `rite-ui --agent NAME post-effects --channel C --id ID` to run hooks, pushes
  and the store's auto-commit in a detached process. `main` handles that mode
  before it opens a window.
- **Layout.** The sidebar collapses below 900 px and the agents panel hides
  below 1180 px (both scaled by zoom) unless the user has set them with
  Ctrl+B and Ctrl+I.
- **Avatars.** Colors come from a hash of the agent's root name (the part
  before the first `/`), so an agent's workers share its color.

## Debugging

| Variable | Effect |
| --- | --- |
| `RITE_UI_OPEN` | Open something at startup: `help`, `switch`, `agents`, `claims`, `search:QUERY` or `agent:NAME` |
| `RITE_UI_QUIET` | No desktop notifications |
| `RITE_UI_LOG` | Log filter, for example `rite_ui=debug` (default `warn`) |

Set `XDG_CONFIG_HOME` to a scratch folder to keep test runs out of your own
settings, and `RITE_DATA_DIR` to keep them out of your own store.
`scripts/demo-store.sh DIR` makes a small store with agents, claims,
threads, an attachment and DMs, and settings that leave some of it unread.

## Tests

The UI tests post to a temporary store and use the GPUI Kit test window.
Only Kit components can be found by id, so the tests hover a message by
sending a mouse move to the bounds of its (hidden) toolbar button, and find
sidebar items by `ElementId::NamedChild(ch-NAME, "0-0")`. Timers need
`cx.executor().advance_clock`.

## Screenshots

```sh
scripts/screenshots.sh
```

This rebuilds the WebP images in `docs/screenshots/` that the README shows.
It makes a demo store in `/tmp/rite-ui-demo` with `scripts/demo-store.sh`,
opens a release build on it once for each image with its own settings,
captures the window at 1440×900 and converts the capture with ImageMagick.
Your store and settings are not used. It needs `rite`, python3, ImageMagick
and the niri compositor for the window capture. To add or change an image,
edit the `shot` calls at the end of the script.

## Social preview

```sh
scripts/social.sh
```

This builds `docs/social.png` (1280×640) from the dark screenshot, so run
`scripts/screenshots.sh` first when the app's look changes. GitHub has no API
for the social preview: upload the file in the repository's Settings, under
General > Social preview. It needs ImageMagick and the Inter font.
