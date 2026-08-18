# Pomo — terminal Pomodoro and work log

Status: implemented baseline, kept as the product specification  
Scope: first release

## 1. Product definition

Pomo is a local-first terminal application for starting focus sessions quickly,
organizing recurring work under projects, and reviewing what happened on any
day. It is keyboard-first, fully usable with a mouse, and stores all durable
state in SQLite.

The primary design principle is that starting a timer must never require
organizing work first. A focus session may have:

- no title and no description;
- a title only;
- a description only;
- both a title and a description;
- a saved task, optionally inside a project; or
- an ad-hoc title/description attached to a project without creating a task.

Projects and tasks improve later review, but they are never prerequisites for
starting work.

### Inspiration carried into Pomo

- **ranger:** spatial `h/j/k/l` navigation, parent/list/preview columns, and
  `h` to move outward / `l` or `Enter` to move inward.
- **gitter:** independently focused panes, a contextual status bar, mouse hit
  testing based on the same layout geometry used to render, draggable pane
  borders, a `Space` which-key menu, and a searchable command palette.
- **Linear:** a project contains a reusable list of tasks; tasks have concise
  titles, longer descriptions, status and priority; loose tasks remain valid;
  list filtering and fast creation are first-class.
- **Google Calendar:** direct day/week/month views, `t` for today, `g` to jump
  to a date, and visible previous/next period navigation.
- **GitHub activity:** month cells include a low-to-high focus-intensity cue,
  while retaining a normal calendar layout rather than becoming a contribution
  graph.

## 2. Core concepts

### Project

A project is an optional container for work, similar to a Linear project. It
has a name, description, color, and lifecycle status. Examples: `Job search`,
`Pomo`, and `Loose admin`.

### Task

A task is a reusable one-line title plus an optional description. It may
belong to exactly one project or be loose. In the start-session UI, the task
list acts like a project-scoped enum: selecting a project narrows the available
titles to that project's saved tasks. The user may always type a new ad-hoc
title instead.

Calling this an "enum" is a UI behavior, not a database enum. A table is used
so tasks can be renamed, described, completed, archived, ordered, and reported
on without a schema migration.

### Timer entry

A timer entry is one focus, short-break, or long-break run. It records planned
duration, actual elapsed focus time, lifecycle state, and timestamps. Focus
entries may reference a project and task, but also store title and description
snapshots so old history remains intelligible after a task is renamed or
archived.

## 3. Invocation

There is one normal invocation:

```text
pomo    Open the full TUI on Home → Today
```

Starting a session, navigating history, managing projects/tasks, and changing
settings all happen inside the TUI. This keeps the interface discoverable and
avoids duplicating the same workflows as terminal subcommands.

`pomo --help` and `pomo --version` are the only informational flags. If a
timer is already active, `pomo` opens Home → Today with that timer visible.
The database enforces the single-active-timer invariant.

## 4. Application layout

`pomo` always starts on **Home**. Home's default and initially selected page is
**Today**. The full-screen TUI has a stable frame:

```text
┌ Pomo ─ Today · Sun Aug 16 ─────────────────────────── 18:42:10 ┐
│ Projects          │ Tasks / sessions     │ Preview / timer     │
│                   │                      │                     │
│ > All work        │ > Write design       │       24:37         │
│   Loose work      │   Fix timer state    │  WRITE DESIGN       │
│   Pomo            │   …                  │  Pomo · Focus        │
│   Job search      │                      │                     │
│                   │                      │  Today: 3 · 1h 15m   │
├───────────────────┴──────────────────────┴─────────────────────┤
│ Today  Projects  Calendar  Settings       j/k move · Space menu│
└────────────────────────────────────────────────────────────────┘
```

- The left pane is the parent scope (views or projects).
- The middle pane is the selected scope's list (tasks or sessions).
- The right pane previews the selected item and hosts the active timer.
- `Tab` / `Shift-Tab` cycles pane focus. Clicking a pane focuses it.
- Borders may be dragged; widths are remembered in settings.
- On narrow terminals, the layout collapses to one pane with `h/l` moving
  between parent, list, and preview. The minimum supported size is 80×24;
  smaller terminals show a useful resize message.
- The footer always shows commands for the currently focused pane.

### Home → Today

Today is the default Home page and the first screen shown on every launch. It
shows today's focus/break timeline, totals, active timer, and the fastest route
to start another session. Returning Home with `g t`, clicking `Today`, or
selecting it from the command menu always returns here.

Press `s` anywhere outside a text field to open **Quick Start**:

```text
┌ Quick Start ─────────────────────────────┐
│ Project      [ Loose work            ▾ ]│
│ Saved task   [ Search or leave blank…  ]│
│ Title        [                         ]│
│ Description  [                         ]│
│ Duration     [ 25m                     ]│
│                                            │
│ Enter start · Ctrl-S save task · Esc cancel│
└────────────────────────────────────────────┘
```

All fields except duration are optional. Choosing a saved task fills title and
description, both still editable for this session. `Ctrl-S` promotes ad-hoc
text to a reusable task before starting.

### Active timer view

The remaining time is the strongest visual element. The view also shows mode
(Focus/Break), title, project, planned end time, current cycle count, and the
next action.

- `Space` pauses/resumes while the timer pane is focused. Globally, `Space`
  opens the command menu; the timer pane consumes a quick tap and the menu is
  available with `?` or by clicking `Commands`. This exception is shown in the
  footer to avoid hidden behavior.
- `x` cancels after confirmation; partial elapsed time remains in history as
  cancelled work.
- `c` marks complete early.
- When focus completes, a break entry is offered or auto-started according to
  settings. The default is a 5-minute short break; every fourth completed
  focus offers a 15-minute long break.
- Closing the TUI does not lose the timer. On reopening, remaining time is
  reconstructed from persisted timestamps and pauses.

### Projects view

This is the work catalog, borrowing Linear's fast project/task model without
trying to become a full issue tracker.

```text
┌ Projects ─────────┬ Pomo tasks ───────────┬ Task detail ─────────┐
│ > Pomo        ●   │ > Design        doing │ Design               │
│   Job search  ●   │   Timer engine   todo │ Architecture notes…  │
│   Archived (2)    │   Mouse support  todo │ 5 sessions · 2h 05m  │
└───────────────────┴───────────────────────┴──────────────────────┘
```

- `a` adds a project or task, depending on focused pane.
- `e` edits; `x` archives; completed/archived items remain in history.
- Task statuses: backlog, todo, in progress, done, cancelled.
- Project statuses: active, paused, completed, archived.
- Tasks have optional priority and estimated Pomodoros for lightweight
  planning and comparison with actual completed sessions.
- `/` filters the focused list. Filters are transient in v1.
- Pressing `s` on a task starts it immediately; `Enter`/`l` opens details.

### History calendar

History has three calendar modes and an agenda fallback:

- **Month (`m`):** conventional Monday- or Sunday-start month grid. Each day
  displays focus count, focused minutes, and an intensity tint. The tint uses
  thresholds calculated from the previous 12 weeks, so it remains meaningful
  to the user's own pace.
- **Week (`w`):** seven vertical day columns and an hourly axis. Focus entries
  appear as blocks positioned by start/end time, similar to Google Calendar.
- **Day (`d`):** chronological entries, summary by project/task, descriptions,
  interruptions, and focus/break totals.
- **Agenda (`a`):** compact chronological list for narrow terminals.

Navigation is contextual:

| Key | Month | Week | Day/detail |
| --- | --- | --- | --- |
| `h` / `l` | previous/next day | previous/next day | outward/detail |
| `j` / `k` | next/previous week | later/earlier time | next/previous entry |
| `[` / `]` | previous/next month | previous/next week | previous/next day |
| `Enter` | open selected day | open selected entry/day | open entry |
| `t` | today | today | today |
| `g` | jump to date | jump to date | jump to date |
| `m/w/d/a` | switch view | switch view | switch view |

Mouse behavior mirrors the keyboard: click a day to open it, click an entry to
inspect it, use the wheel to move/scroll the region under the pointer, and
click visible view tabs or period arrows. No essential action is mouse-only.

Day totals count a focus entry on the local calendar day on which it started.
The detailed timeline visually clips an entry across midnight into both days,
but does not double-count its duration.

### Settings

Settings is a normal TUI page, opened with `g s`, the `Settings` footer tab,
or the command menu. No separate terminal command is needed. It contains
editable sections for timer lengths, break behavior, calendar/timezone,
terminal feedback, and layout. `j/k` selects a setting, `Enter`/`l` edits,
and `Esc` returns to Home → Today. Changes are validated and saved to SQLite
when confirmed.

Initial settings are 25-minute focus, 5-minute short break, 15-minute long
break every 4 completed focuses, no automatic start, Monday week start, and
the system timezone. Per-run duration overrides do not change defaults.

## 5. Global interaction model

### Keys

| Key | Action |
| --- | --- |
| `j/k` or arrows | move selection / scroll |
| `h` | collapse or move to parent pane |
| `l` or `Enter` | expand/open selection |
| `Tab` / `Shift-Tab` | next/previous pane |
| `s` | quick start, or start selected task |
| `g t` | Today |
| `g p` | Projects |
| `g c` | Calendar |
| `g s` | Settings |
| `/` | filter/search current list |
| `:` | internal command line (`start`, `edit`, `go`, `settings`) |
| `Space` | contextual which-key menu (except active timer control) |
| `?` | searchable command palette / full key help |
| `Esc` | close modal, clear filter, or move outward |
| `q` | quit when no modal/editor is active |

Text inputs use normal editing keys and do not trigger global single-letter
commands. `Esc` leaves text-input mode. Destructive actions require a clear
confirmation and remain uncommon because normal removal is archival.

### Mouse

The event router uses the exact computed pane rectangles used by the renderer.
It supports click-to-focus/select, buttons, tabs, calendar cells, scroll wheel,
and divider dragging. Mouse support is additive: every mouse action has a
keyboard equivalent.

### Command menu

`Space` shows available key sequences grouped by destination, timer, work,
view, and edit. `?` searches every registered command by name. Commands are
declared once with label, keybinding, contexts, and action; footer hints,
which-key, palette, and mouse buttons read the same registry.

## 6. Language and dependencies

### Choice: Rust

Rust is the best fit because it can ship Pomo as one fast native executable,
has mature terminal and SQLite libraries, and makes timer/state transitions
explicit and testable. It has a higher compile-time cost than Python or Go,
but users do not need a language runtime, virtual environment, or a system
SQLite installation.

### Direct runtime dependencies

| Crate | Purpose | Rationale |
| --- | --- | --- |
| `ratatui` | widgets, layout, drawing | mature, flexible TUI rendering without imposing an app architecture |
| `crossterm` | terminal setup and keyboard/mouse events | cross-platform raw mode, alternate screen, mouse capture |
| `rusqlite` with `bundled` | SQLite access | small synchronous API; bundled SQLite enables a self-contained binary |
| `chrono` | UTC/local timestamps and calendar math | reliable day/week/month calculations and formatting |
| `chrono-tz` | explicit IANA timezones | stable history views when system timezone or DST changes |
| `serde` + `toml` | optional config import/export | human-readable key/theme override files; SQLite remains authoritative |
| `directories` | OS-appropriate data/config paths | avoids hard-coded home-directory assumptions |
| `uuid` | stable public IDs | supports safe import/export later without exposing row ordering |
| `thiserror` | typed internal errors | clear separation of DB, terminal, validation, and timer failures |
| `anyhow` | application-boundary error reporting | concise top-level context and user-facing failures |

No async runtime is needed. One event loop handles terminal input and a
250-millisecond timer tick. Database work is local and short. Sound and desktop
notifications are deliberately excluded from the first implementation; the
terminal bell can be used without another dependency.

### Files and installation

```text
~/.local/share/pomo/pomo.db        Linux default data path
~/Library/Application Support/Pomo/pomo.db   macOS default data path
~/.config/pomo/config.toml         optional key/theme overrides
```

`POMO_DATA_DIR` overrides the data location for portable/testing use. The
release artifacts are single binaries; package-manager installation can be
added after the core workflow stabilizes.

## 7. Architecture

```text
program start ─> Home → Today ─> application actions ─> timer state machine ─> SQLite
                                      │
TUI keyboard/mouse events ────────────┴─> view model ─> layout/render
```

Suggested modules:

```text
src/
  main.rs            executable entry and terminal lifecycle
  app.rs             current route, focus, modal and action dispatch
  command.rs         single command registry for keys/menu/palette
  domain/             Project, Task, TimerEntry, Settings and validation
  timer/              pure timer state machine and recovery calculations
  db/                 connection, migrations and focused repositories
  ui/
    layout.rs         one geometry solver and hit-test rectangles
    today.rs
    projects.rs
    calendar.rs
    day.rs
    settings.rs
    components/       lists, forms, timer, status bar, command palette
```

Important rules:

1. Domain actions such as `StartFocus`, `Pause`, `Resume`, `Complete`, and
   `Cancel` are dispatched through one application action layer; views never
   write SQL directly.
2. The timer is a validated state machine. Invalid transitions fail instead
   of silently corrupting elapsed time.
3. Screen/pane state (cursor, scroll, filter) stays local to the screen. The
   app owns only route, active modal, and shared domain snapshots.
4. Layout is calculated once per frame. Rendering, mouse routing, borders and
   divider dragging consume the same rectangles.
5. Each state-changing DB action is a transaction. Foreign keys, WAL mode, a
   busy timeout, and schema migrations are enabled at connection startup.
6. UTC timestamps and durations are persisted; local timezone conversion is a
   presentation/reporting concern.

### Timer recovery

Within a running process, remaining time uses a monotonic clock. For recovery
after exit/crash it uses persisted UTC timestamps:

```text
elapsed = now - started_at - paused_seconds
          - (now - last_resumed_at, only when currently paused: 0)
remaining = planned_duration - elapsed
```

More directly: while running, elapsed is `now - started_at - paused_seconds`;
while paused, it is `paused_at - started_at - paused_seconds`. Every
pause/resume transition is transactional and also appended to `timer_events`
for audit/debugging. If recovery finds that a running timer passed its planned
end, the UI asks whether to record it as completed at the planned end or keep
the extra elapsed time; the default is planned completion.

## 8. SQLite schema

SQLite is configured with:

```sql
PRAGMA foreign_keys = ON;
PRAGMA journal_mode = WAL;
PRAGMA busy_timeout = 3000;
```

All timestamps are Unix milliseconds in UTC. Durations are integer seconds.
IDs are UUID strings so future export/import can merge records safely.

```sql
CREATE TABLE schema_migrations (
    version       INTEGER PRIMARY KEY,
    name          TEXT NOT NULL,
    applied_at_ms INTEGER NOT NULL
);

CREATE TABLE settings (
    id                        INTEGER PRIMARY KEY CHECK (id = 1),
    focus_seconds             INTEGER NOT NULL DEFAULT 1500 CHECK (focus_seconds > 0),
    short_break_seconds       INTEGER NOT NULL DEFAULT 300 CHECK (short_break_seconds > 0),
    long_break_seconds        INTEGER NOT NULL DEFAULT 900 CHECK (long_break_seconds > 0),
    long_break_every          INTEGER NOT NULL DEFAULT 4 CHECK (long_break_every > 0),
    auto_start_break          INTEGER NOT NULL DEFAULT 0 CHECK (auto_start_break IN (0, 1)),
    auto_start_focus          INTEGER NOT NULL DEFAULT 0 CHECK (auto_start_focus IN (0, 1)),
    week_starts_on            INTEGER NOT NULL DEFAULT 1 CHECK (week_starts_on BETWEEN 0 AND 6),
    timezone                  TEXT,
    terminal_bell             INTEGER NOT NULL DEFAULT 1 CHECK (terminal_bell IN (0, 1)),
    left_pane_percent         INTEGER NOT NULL DEFAULT 22 CHECK (left_pane_percent BETWEEN 10 AND 60),
    middle_pane_percent       INTEGER NOT NULL DEFAULT 38 CHECK (middle_pane_percent BETWEEN 15 AND 70),
    created_at_ms             INTEGER NOT NULL,
    updated_at_ms             INTEGER NOT NULL
);

CREATE TABLE projects (
    id            TEXT PRIMARY KEY,
    name          TEXT NOT NULL CHECK (length(trim(name)) > 0),
    description   TEXT,
    color         TEXT,
    status        TEXT NOT NULL DEFAULT 'active'
                  CHECK (status IN ('active', 'paused', 'completed', 'archived')),
    sort_order    INTEGER NOT NULL DEFAULT 0,
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    archived_at_ms INTEGER
);

CREATE UNIQUE INDEX projects_live_name_uq
    ON projects(lower(name))
    WHERE archived_at_ms IS NULL;

CREATE INDEX projects_status_order_idx
    ON projects(status, sort_order, name);

CREATE TABLE tasks (
    id                  TEXT PRIMARY KEY,
    project_id          TEXT REFERENCES projects(id) ON DELETE SET NULL,
    title               TEXT NOT NULL CHECK (length(trim(title)) > 0),
    description         TEXT,
    status              TEXT NOT NULL DEFAULT 'todo'
                        CHECK (status IN ('backlog', 'todo', 'in_progress', 'done', 'cancelled')),
    priority            INTEGER CHECK (priority BETWEEN 0 AND 4),
    estimate_pomodoros  INTEGER CHECK (estimate_pomodoros >= 0),
    sort_order          INTEGER NOT NULL DEFAULT 0,
    created_at_ms       INTEGER NOT NULL,
    updated_at_ms       INTEGER NOT NULL,
    completed_at_ms     INTEGER,
    archived_at_ms      INTEGER
);

-- A live title behaves as a unique project-scoped choice. Loose tasks have
-- their own namespace because NULL values do not conflict in a normal index.
CREATE UNIQUE INDEX tasks_project_title_uq
    ON tasks(project_id, lower(title))
    WHERE project_id IS NOT NULL AND archived_at_ms IS NULL;

CREATE UNIQUE INDEX tasks_loose_title_uq
    ON tasks(lower(title))
    WHERE project_id IS NULL AND archived_at_ms IS NULL;

CREATE INDEX tasks_project_status_order_idx
    ON tasks(project_id, status, sort_order, title);

CREATE TABLE timer_entries (
    id                        TEXT PRIMARY KEY,
    entry_type                TEXT NOT NULL
                              CHECK (entry_type IN ('focus', 'short_break', 'long_break')),
    status                    TEXT NOT NULL
                              CHECK (status IN ('running', 'paused', 'completed', 'cancelled')),
    project_id                TEXT REFERENCES projects(id) ON DELETE SET NULL,
    task_id                   TEXT REFERENCES tasks(id) ON DELETE SET NULL,
    title_snapshot            TEXT,
    description_snapshot      TEXT,
    planned_duration_seconds  INTEGER NOT NULL CHECK (planned_duration_seconds > 0),
    elapsed_seconds           INTEGER CHECK (elapsed_seconds IS NULL OR elapsed_seconds >= 0),
    paused_seconds            INTEGER NOT NULL DEFAULT 0 CHECK (paused_seconds >= 0),
    started_at_ms             INTEGER NOT NULL,
    last_resumed_at_ms        INTEGER,
    paused_at_ms              INTEGER,
    finished_at_ms            INTEGER,
    created_at_ms             INTEGER NOT NULL,
    updated_at_ms             INTEGER NOT NULL,
    CHECK (
      entry_type = 'focus'
      OR (project_id IS NULL AND task_id IS NULL
          AND title_snapshot IS NULL AND description_snapshot IS NULL)
    ),
    CHECK (
      (status IN ('running', 'paused') AND finished_at_ms IS NULL)
      OR (status IN ('completed', 'cancelled') AND finished_at_ms IS NOT NULL)
    ),
    CHECK (
      (status = 'running' AND last_resumed_at_ms IS NOT NULL AND paused_at_ms IS NULL)
      OR (status = 'paused' AND paused_at_ms IS NOT NULL)
      OR status IN ('completed', 'cancelled')
    )
);

-- Prevent two terminal processes from starting overlapping active timers.
CREATE UNIQUE INDEX timer_entries_single_active_uq
    ON timer_entries((1))
    WHERE status IN ('running', 'paused');

CREATE INDEX timer_entries_started_idx
    ON timer_entries(started_at_ms DESC);

CREATE INDEX timer_entries_project_started_idx
    ON timer_entries(project_id, started_at_ms DESC)
    WHERE entry_type = 'focus';

CREATE INDEX timer_entries_task_started_idx
    ON timer_entries(task_id, started_at_ms DESC)
    WHERE entry_type = 'focus';

CREATE TABLE timer_events (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    timer_entry_id TEXT NOT NULL REFERENCES timer_entries(id) ON DELETE CASCADE,
    event_type     TEXT NOT NULL
                   CHECK (event_type IN ('started', 'paused', 'resumed', 'completed', 'cancelled', 'edited')),
    occurred_at_ms INTEGER NOT NULL,
    metadata_json  TEXT CHECK (metadata_json IS NULL OR json_valid(metadata_json))
);

CREATE INDEX timer_events_entry_time_idx
    ON timer_events(timer_entry_id, occurred_at_ms);
```

### Schema invariants handled by the application

SQLite checks the important local shapes, while transactions enforce rules
that require looking at multiple rows:

- a selected task and selected project must agree;
- starting a focus snapshots the effective title and description;
- `elapsed_seconds` is finalized on completion/cancellation;
- only completed focus entries advance the long-break cycle;
- archiving never rewrites or deletes history;
- task/project renames never rewrite snapshots in old entries; and
- editing historical organization updates foreign keys only when explicitly
  requested, while snapshots remain the recorded-at-the-time labels unless the
  user edits them too.

## 9. Reporting queries and history behavior

The initial history queries should be simple indexed aggregations, not cached
summary tables. For a requested local date range, the application converts
the range boundaries to UTC and queries completed/cancelled focus entries by
`started_at_ms`.

Each day reports:

- completed focus count;
- completed focused seconds;
- cancelled/partial focused seconds separately;
- break seconds;
- first start and last finish;
- totals grouped by project and task; and
- entries in chronological order.

Cancelled work is visible but never silently counted as a completed Pomodoro.
If reports become slow at very large histories, a derived daily summary table
can be introduced by migration; it is unnecessary for the first version and
would add invalidation complexity.

## 10. Testing and acceptance criteria

### Domain/database tests

- start all four metadata combinations: unnamed, title-only,
  description-only, and title+description;
- saved project task and loose task selection;
- single-active-timer constraint across two DB connections;
- pause/resume/complete/cancel elapsed-time calculations;
- crash/reopen recovery before and after planned end;
- short/long break selection and per-run duration overrides;
- task/project rename and archive without history loss;
- DST transitions and sessions near local midnight; and
- migration from every released schema version.

### TUI tests

- deterministic frame snapshots at 80×24, 120×35, and 180×50;
- key navigation and focus behavior for every pane;
- command registry consistency (footer/menu/palette);
- mouse hit tests use rendered rectangles;
- clicking calendar days and entries opens correct details;
- narrow-layout collapse and terminal resize; and
- terminal state is restored after normal exit and panic.

### First-release acceptance

The first release is successful when a new user can:

1. install/copy one binary, run `pomo`, and land on Home → Today;
2. start an unnamed session without filling any metadata fields;
3. create a project and reusable task, then start it;
4. pause, resume, complete, or cancel without losing accurate elapsed time;
5. change default focus and break durations;
6. navigate Today, Projects, Month, Week, and Day with keys or mouse;
7. open any past day and understand what was worked on; and
8. quit and reopen while an active timer continues correctly.

## 11. Deliberate non-goals for the first release

- cloud sync, accounts, or collaboration;
- mobile/GUI clients;
- full Linear-style issues, dependencies, cycles, or comments;
- calendar-provider integration;
- background daemon requirements;
- notifications beyond terminal bell/status; and
- cached analytics or gamification/streak pressure.

These can be added later without changing the core project/task/timer model.

## 12. Proposed implementation milestones

1. **Skeleton:** executable/terminal lifecycle, Home → Today, migration runner,
   Settings page, static three-pane shell, and command registry.
2. **Timer:** quick start, active timer, pause/resume/complete/cancel, recovery,
   and Today integration.
3. **Work catalog:** project/task CRUD, task-scoped start, archival and filters.
4. **Today/history:** day totals and detail, then month/week/agenda calendar.
5. **Mouse and polish:** complete hit maps, divider dragging, themes, empty/error
   states, terminal-resize behavior.
6. **Release hardening:** integration tests, import/export/backup command,
   packaging, and documentation.

## References

- ranger: <https://github.com/ranger/ranger>
- gitter: <https://github.com/MoyezM/gitter>
- Linear projects: <https://linear.app/docs/projects>
- Linear display options: <https://linear.app/docs/display-options>
- Google Calendar shortcuts: <https://support.google.com/calendar/answer/37034>
