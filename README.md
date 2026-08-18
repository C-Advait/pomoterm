# Pomo

Pomo is a local-first Pomodoro timer and work log that runs entirely in the
terminal. It opens on Home → Today, supports Vim-style navigation and mouse
input, organizes reusable tasks under optional projects, and stores all state
in SQLite.

## Install

Rust 1.88 or newer is required to build Pomo.

```sh
cargo install --path .
pomo
```

For development:

```sh
cargo run
cargo test --all-features
cargo clippy --all-targets --all-features -- -D warnings
```

`pomo --help` and `pomo --version` are the only command-line flags. Timers,
projects, history, and settings are all managed inside the TUI.

## Core workflow

- Press `s` to open Quick Start. Every metadata field is optional.
- Use `Tab`/`Shift-Tab` between panes and `h/j/k/l` within them.
- Press `Space` in the timer pane to pause or resume.
- Press `c` to complete early or `x` to cancel with confirmation.
- Use `g t`, `g p`, `g c`, and `g s` for Today, Projects, Calendar, and
  Settings.
- Click tabs, rows, calendar days, entries, and settings with the mouse. Drag
  pane dividers to resize them.
- Press `Space` outside the active timer pane for grouped key help, or `?` for
  the searchable command palette.

History includes Month, Week, Day, and Agenda views. Use `m`, `w`, `d`, or `a`
to switch, `[`/`]` to move by period, and `g` to jump to a date.

## Data

Pomo uses a bundled SQLite library. The database is stored at:

- macOS: `~/Library/Application Support/Pomo/pomo.db`
- Linux: `~/.local/share/pomo/pomo.db`

Set `POMO_DATA_DIR` to use a different folder, which is useful for portable
installs and testing.

See [DESIGN.md](DESIGN.md) for the complete product and schema design.
