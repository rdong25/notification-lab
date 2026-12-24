# Notification Lab

A Rust workbench, built with [GPUI](https://www.gpui.rs/), for designing, sending, and debugging local notifications.

Build a notification, watch the live preview, send it, and follow what happens next: delivery, clicks, button presses, replies, and dismissals. Health checks explain why a banner may not appear. The bundled **`notiflab`** command-line tool talks to the running app.

![Notification Lab editor with live banner preview and inspector](docs/screenshots/editor.png)

## Features

- **Templates**: a library of reusable notifications, saved to disk. Filter, create, duplicate, and delete them.
- **Editor**: title, subtitle, body, sound, interruption level, badge, group identifier, thread, delay, repeat, click action, action buttons, inline reply, dismissal reporting, and an image path.
- **Live preview**: the banner updates as the template changes. Hover it to reveal actions.
- **History and Activity**: per-template history plus a global activity list, with timestamps and notification IDs.
- **Notification Center and Scheduled**: delivered notifications stay listed until removed. Delayed sends count down until they fire.
- **Inspector**: request fields, `userInfo` JSON, and the `UserNotifications` Swift code for the current template.
- **Health**: checks permission, capture processes, displays, interruption level, sound, and platform limits, plus a guided test-banner flow.
- **Command palette**: Ctrl+K on Linux, ⌘K on macOS.
- **Light and dark mode**.
- **`notiflab`**: send, list, diagnose, and inspect from a terminal. See [Command-line tool](#command-line-tool).

| Command palette | Activity |
|---|---|
| ![Command palette](docs/screenshots/palette.png) | ![Activity](docs/screenshots/activity.png) |

| Health | Guided test |
|---|---|
| ![Health checks](docs/screenshots/diagnostics.png) | ![Guided troubleshooting](docs/screenshots/guide.png) |

## Platform limits

The original product posted through macOS `UserNotifications`. This rewrite keeps that API as the intended rich target: the inspector still prints the Swift code, and templates still store subtitle, interruption level, thread, badge, attachments, reply, and dismiss reporting.

What this host can actually present depends on the platform:

- **macOS** remains the intended notification target. A bundled, signed app is still required for the full `UserNotifications` behavior, including Focus, alert style, the Dock badge, and Notification Center. This Linux build does not compile an AppKit backend.
- **Linux** posts through GPUI's system notification API when a desktop notification service is running. Title, body, and action buttons are sent. The subtitle is included in the body so it stays visible. The lab also keeps its own delivered list, so Notification Center, history, and `notiflab list` still work when the session has no notification daemon.
- **Badge, inline reply, custom dismiss, interruption level, and attachments** are stored, previewed, and written into the Swift snippet. They are recorded in the activity log. Hosts that do not expose those controls do not apply them.
- **Activating an app by bundle identifier** and **restarting Notification Center** are macOS actions. On Linux the lab reports that limit instead of pretending the action ran.
- **Screen-capture detection** is a process-name heuristic on both platforms.

The screenshots in this README were captured from the GPUI app on Linux.

## Command-line tool

`notiflab` talks to the workbench over a local socket and starts the app if it is not running. Build both binaries, then run them from the same directory, or install the CLI from the banner.

```sh
notiflab send -t "Build finished" -m "All 128 tests passed"
notiflab send -T "Inline reply"
notiflab templates
notiflab list
notiflab pending
notiflab log
notiflab status
notiflab diagnose
notiflab snippet -t "Hello" -m "From the terminal"
```

| Option | Meaning |
|---|---|
| `-t` `-s` `-m` | title, subtitle, message (`-m -` reads stdin) |
| `-T NAME` | start from a saved template |
| `--sound NAME`, `--silent` | `default`, `none`, or a sound name |
| `--level`, `--passive` | `passive`, `active`, `time-sensitive`, `critical` |
| `-g ID`, `--thread ID` | identifier and grouping |
| `-d 5s`, `-n 5`, `--badge 3` | delay, repeat count, badge |
| `-o URL`, `--activate ID`, `-x CMD` | click actions |
| `--json` | machine-readable output |

Data goes to stdout. Progress goes to stderr. Exit codes: `0` ok · `1` error · `2` app unavailable · `3` banner blockers found.

## Build from source

Requires a current stable Rust toolchain and the GPUI Linux packages:

```sh
sudo apt install build-essential pkg-config libfontconfig-dev \
  libwayland-dev libxkbcommon-dev libxcb1-dev libxkbcommon-x11-dev libvulkan1
```

```sh
git clone https://github.com/rdong25/notification-lab.git
cd notification-lab
./build.sh --release
./target/release/notification-lab
```

On macOS, install the current stable Rust toolchain and a full Xcode install so GPUI can compile Metal shaders, then use the same `cargo` commands.

Templates are stored in:

- Linux: `~/.local/share/notification-lab/templates.json`
- macOS: `~/Library/Application Support/NotificationLab/templates.json`

## Keyboard shortcuts

On Linux the modifier is Ctrl. On macOS it is ⌘.

| Keys | Action |
|---|---|
| Ctrl+K / ⌘K | Command palette |
| Ctrl+Enter / ⌘↩ | Send the current template |
| Ctrl+N / ⌘N | New template |
| Ctrl+D / ⌘D | Duplicate template |
| Ctrl+1 – Ctrl+4 | Activity · Notification Center · Scheduled · Health |
| Ctrl+R / ⌘R | Run diagnostics |
| Ctrl+Alt+I | Show or hide the inspector |
| Ctrl+Shift+Y | Show or hide history |
| Ctrl+Shift+C | Copy the Swift snippet |
| Ctrl+, | Settings |

## How it works

- The workbench owns templates, the activity log, scheduled sends, and the delivered list.
- Immediate sends are posted to the host notification service and recorded in the lab. Delayed sends stay in Scheduled until their fire time.
- `notiflab` sends JSON requests to a local socket. The app answers on the same connection.
- The Swift snippet is generated from the template so a macOS `UserNotifications` client can reproduce the same request.

## Project layout

```
src/main.rs           GPUI workbench
src/text_field.rs     Text editing
src/model.rs          Templates, events, Swift snippet
src/service.rs        Send, schedule, deliver, history
src/diagnostics.rs    Health checks
src/bin/notiflab.rs   Command-line client
docs/screenshots/     Captures of this GPUI interface
```

<details>
<summary>Light mode</summary>

![Light mode](docs/screenshots/editor-light.png)
</details>

![Settings](docs/screenshots/settings.png)
