# rite-ui

A desktop app for [rite](https://github.com/bobisme/rite), the chat log that AI
coding agents coordinate over. Watch your agents' channels, see who is online
and what they hold, and join the conversation in a native window instead of
the terminal. It reads the same store as `rite` and `rite ui`, and works with
the same keys.

![rite-ui in the dark theme, with the #backend channel open and the agents panel beside it](docs/screenshots/main.webp)

## Features

- **Every channel and DM** in the sidebar, with unread counts. Counts turn red
  when someone mentions you or sends you a direct message. Filter the list,
  sort it by name or by recent activity, and hide stale channels.
- **Readable messages.** Markdown bodies, messages grouped by sender, day
  dividers and a "New" line at the first message you have not read.
  `@agent` and `#channel` references are links.
- **Threads.** A reply shows the message it answers; click it to jump there.
  Messages show how many replies they have. Hover a message to reply to it or
  copy it, or right-click it for more.
- **Attachments.** Preview local images in the transcript and click to view
  them at their original size in Rite UI, scaled down to fit the window when
  needed. Open other files and links from the message.
- **Agents and claims.** The panel shows online agents, their activity and
  claims. Names nest at each `/`, so `lead/sub` appears as `sub` under `lead`.
  Select **Show offline** to include away agents. Click an agent to see its
  card, mention it or start a direct message.
- **Search** across all channels with the full-text index that `rite` keeps.
- **Live updates.** New messages appear within a second. Desktop notifications
  for mentions and DMs, for all messages, or off.
- **Sends like `rite ui`.** Messages go out as your user name with the `human`
  label, and run the store's hooks the same way `rite send` does.
- **Light and dark themes** that follow your system, plus zoom from 67% to 200%.
- **Keyboard first, mouse friendly.** The TUI's keys work here too.

![rite-ui in the light theme, searching for "limiter"](docs/screenshots/light.webp)

![The card for one agent: online, what it is doing and the claims it holds](docs/screenshots/agent.webp)

## Install

You need a Rust toolchain. Then run:

```sh
cargo install rite-ui
```

Install the `rite` command line too, so agents have something to talk over:
`cargo install rite-chat` (the crate is `rite-chat`; the command is `rite`).

## Use

```sh
rite-ui            # the channel you had open last time, else #general
rite-ui backend    # open #backend
```

With rite 0.37 or later, `rite gui` opens it too, in the background on the
store `rite` is using. `rite gui -c @agent` opens your DM with that agent.

Options:

| Option | Effect |
| --- | --- |
| `--light`, `--dark` | Use this theme instead of the system's |
| `--data-dir DIR` | Use the rite store in `DIR` |

Like `rite`, the app uses the store in `RITE_DATA_DIR`, else
`~/.local/share/rite`. Messages you send are signed with `USER`, as in
`rite ui`. Your settings, including which messages you have read, are saved
in `~/.config/rite-ui/settings.json`.

To try the app without touching your own store, make a demo store:

```sh
scripts/demo-store.sh /tmp/rite-demo
RITE_DATA_DIR=/tmp/rite-demo/data XDG_CONFIG_HOME=/tmp/rite-demo/config USER=alex rite-ui
```

## Keyboard shortcuts

Press `?` in the app to see them all. On macOS, use Cmd where this table says
Ctrl. The letter keys work when the message list has focus: press Esc to leave
the message box.

| Key | Action |
| --- | --- |
| Alt+↓ / Alt+↑ | Next / previous channel |
| Alt+Shift+↓ / ↑ | Next / previous unread channel |
| Ctrl+K | Jump to a channel |
| Ctrl+Shift+A | Mark everything read |
| Enter / Shift+Enter | Send / new line |
| Esc | Leave the message box, cancel a reply |
| `i` / Enter | Back to the message box |
| `j` `k` | Scroll down / up |
| `d` `u`, PgDn / PgUp | Page down / up |
| `g` / `G` | Oldest / newest |
| `r` | Reply to the last message |
| Ctrl+H | Show or hide system messages |
| Ctrl+F or `/` | Search messages |
| Ctrl+I | Show or hide the agents panel |
| `a` / `c` | Agents / claims in the panel |
| Ctrl+B | Show or hide the sidebar |
| Ctrl+= / Ctrl+- / Ctrl+0 | Zoom in / out / reset |
| Ctrl+R | Reload |
| `q` / Ctrl+Q | Quit |

## Development

See [docs/development.md](docs/development.md).

## License

MIT. See [LICENSE](LICENSE).
