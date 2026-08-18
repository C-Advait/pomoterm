use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, anyhow, bail};
use chrono::{Local, LocalResult, NaiveDate, NaiveDateTime, TimeZone, Utc};
use directories::BaseDirs;
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use crate::model::{
    EntryType, NewFocus, Project, ProjectDraft, ProjectStatus, Settings, Task, TaskDraft,
    TaskStatus, TimerEntry, TimerStatus, clean_optional,
};

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS schema_migrations (
    version INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    applied_at_ms INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    focus_seconds INTEGER NOT NULL DEFAULT 1500 CHECK (focus_seconds > 0),
    short_break_seconds INTEGER NOT NULL DEFAULT 300 CHECK (short_break_seconds > 0),
    long_break_seconds INTEGER NOT NULL DEFAULT 900 CHECK (long_break_seconds > 0),
    long_break_every INTEGER NOT NULL DEFAULT 4 CHECK (long_break_every > 0),
    auto_start_break INTEGER NOT NULL DEFAULT 0 CHECK (auto_start_break IN (0,1)),
    auto_start_focus INTEGER NOT NULL DEFAULT 0 CHECK (auto_start_focus IN (0,1)),
    week_starts_on INTEGER NOT NULL DEFAULT 1 CHECK (week_starts_on BETWEEN 0 AND 6),
    timezone TEXT,
    terminal_bell INTEGER NOT NULL DEFAULT 1 CHECK (terminal_bell IN (0,1)),
    left_pane_percent INTEGER NOT NULL DEFAULT 22 CHECK (left_pane_percent BETWEEN 10 AND 60),
    middle_pane_percent INTEGER NOT NULL DEFAULT 38 CHECK (middle_pane_percent BETWEEN 15 AND 70),
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS projects (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL CHECK (length(trim(name)) > 0),
    description TEXT,
    color TEXT,
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active','paused','completed','archived')),
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    archived_at_ms INTEGER
);
CREATE UNIQUE INDEX IF NOT EXISTS projects_live_name_uq ON projects(lower(name)) WHERE archived_at_ms IS NULL;
CREATE INDEX IF NOT EXISTS projects_status_order_idx ON projects(status, sort_order, name);
CREATE TABLE IF NOT EXISTS tasks (
    id TEXT PRIMARY KEY,
    project_id TEXT REFERENCES projects(id) ON DELETE SET NULL,
    title TEXT NOT NULL CHECK (length(trim(title)) > 0),
    description TEXT,
    status TEXT NOT NULL DEFAULT 'todo' CHECK (status IN ('backlog','todo','in_progress','done','cancelled')),
    priority INTEGER CHECK (priority BETWEEN 0 AND 4),
    estimate_pomodoros INTEGER CHECK (estimate_pomodoros >= 0),
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    completed_at_ms INTEGER,
    archived_at_ms INTEGER
);
CREATE UNIQUE INDEX IF NOT EXISTS tasks_project_title_uq ON tasks(project_id, lower(title))
  WHERE project_id IS NOT NULL AND archived_at_ms IS NULL;
CREATE UNIQUE INDEX IF NOT EXISTS tasks_loose_title_uq ON tasks(lower(title))
  WHERE project_id IS NULL AND archived_at_ms IS NULL;
CREATE INDEX IF NOT EXISTS tasks_project_status_order_idx ON tasks(project_id, status, sort_order, title);
CREATE TABLE IF NOT EXISTS timer_entries (
    id TEXT PRIMARY KEY,
    entry_type TEXT NOT NULL CHECK (entry_type IN ('focus','short_break','long_break')),
    status TEXT NOT NULL CHECK (status IN ('running','paused','completed','cancelled')),
    project_id TEXT REFERENCES projects(id) ON DELETE SET NULL,
    task_id TEXT REFERENCES tasks(id) ON DELETE SET NULL,
    title_snapshot TEXT,
    description_snapshot TEXT,
    planned_duration_seconds INTEGER NOT NULL CHECK (planned_duration_seconds > 0),
    elapsed_seconds INTEGER CHECK (elapsed_seconds IS NULL OR elapsed_seconds >= 0),
    paused_seconds INTEGER NOT NULL DEFAULT 0 CHECK (paused_seconds >= 0),
    started_at_ms INTEGER NOT NULL,
    last_resumed_at_ms INTEGER,
    paused_at_ms INTEGER,
    finished_at_ms INTEGER,
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    CHECK (entry_type = 'focus' OR (project_id IS NULL AND task_id IS NULL AND title_snapshot IS NULL AND description_snapshot IS NULL)),
    CHECK ((status IN ('running','paused') AND finished_at_ms IS NULL) OR (status IN ('completed','cancelled') AND finished_at_ms IS NOT NULL)),
    CHECK ((status = 'running' AND last_resumed_at_ms IS NOT NULL AND paused_at_ms IS NULL)
        OR (status = 'paused' AND paused_at_ms IS NOT NULL) OR status IN ('completed','cancelled'))
);
CREATE UNIQUE INDEX IF NOT EXISTS timer_entries_single_active_uq ON timer_entries((1)) WHERE status IN ('running','paused');
CREATE INDEX IF NOT EXISTS timer_entries_started_idx ON timer_entries(started_at_ms DESC);
CREATE INDEX IF NOT EXISTS timer_entries_project_started_idx ON timer_entries(project_id, started_at_ms DESC) WHERE entry_type = 'focus';
CREATE INDEX IF NOT EXISTS timer_entries_task_started_idx ON timer_entries(task_id, started_at_ms DESC) WHERE entry_type = 'focus';
CREATE TABLE IF NOT EXISTS timer_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    timer_entry_id TEXT NOT NULL REFERENCES timer_entries(id) ON DELETE CASCADE,
    event_type TEXT NOT NULL CHECK (event_type IN ('started','paused','resumed','completed','cancelled','edited')),
    occurred_at_ms INTEGER NOT NULL,
    metadata_json TEXT CHECK (metadata_json IS NULL OR json_valid(metadata_json))
);
CREATE INDEX IF NOT EXISTS timer_events_entry_time_idx ON timer_events(timer_entry_id, occurred_at_ms);
"#;

pub struct Database {
    conn: Connection,
    path: PathBuf,
}

impl Database {
    pub fn open_default() -> Result<Self> {
        let directory = if let Some(path) = std::env::var_os("POMO_DATA_DIR") {
            PathBuf::from(path)
        } else {
            BaseDirs::new()
                .context("could not determine a local data directory")?
                .data_local_dir()
                .join(if cfg!(target_os = "macos") {
                    "Pomo"
                } else {
                    "pomo"
                })
        };
        fs::create_dir_all(&directory)
            .with_context(|| format!("could not create {}", directory.display()))?;
        Self::open(directory.join("pomo.db"))
    }

    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(&path)
            .with_context(|| format!("could not open {}", path.display()))?;
        conn.execute_batch(
            "PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL; PRAGMA busy_timeout = 3000;",
        )?;
        let mut db = Self { conn, path };
        db.migrate()?;
        Ok(db)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn migrate(&mut self) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute_batch(SCHEMA)?;
        let now = Utc::now().timestamp_millis();
        tx.execute(
            "INSERT OR IGNORE INTO schema_migrations(version,name,applied_at_ms) VALUES(1,'initial',?1)",
            [now],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO settings(id,created_at_ms,updated_at_ms) VALUES(1,?1,?1)",
            [now],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn settings(&self) -> Result<Settings> {
        self.conn
            .query_row(
                "SELECT focus_seconds,short_break_seconds,long_break_seconds,long_break_every,
                    auto_start_break,auto_start_focus,week_starts_on,timezone,terminal_bell,
                    left_pane_percent,middle_pane_percent FROM settings WHERE id=1",
                [],
                |row| {
                    Ok(Settings {
                        focus_seconds: row.get(0)?,
                        short_break_seconds: row.get(1)?,
                        long_break_seconds: row.get(2)?,
                        long_break_every: row.get(3)?,
                        auto_start_break: row.get::<_, i64>(4)? != 0,
                        auto_start_focus: row.get::<_, i64>(5)? != 0,
                        week_starts_on: row.get::<_, i64>(6)? as u32,
                        timezone: row.get(7)?,
                        terminal_bell: row.get::<_, i64>(8)? != 0,
                        left_pane_percent: row.get::<_, i64>(9)? as u16,
                        middle_pane_percent: row.get::<_, i64>(10)? as u16,
                    })
                },
            )
            .map_err(Into::into)
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        validate_settings(settings)?;
        self.conn.execute(
            "UPDATE settings SET focus_seconds=?1,short_break_seconds=?2,long_break_seconds=?3,
             long_break_every=?4,auto_start_break=?5,auto_start_focus=?6,week_starts_on=?7,
             timezone=?8,terminal_bell=?9,left_pane_percent=?10,middle_pane_percent=?11,
             updated_at_ms=?12 WHERE id=1",
            params![
                settings.focus_seconds,
                settings.short_break_seconds,
                settings.long_break_seconds,
                settings.long_break_every,
                settings.auto_start_break as i64,
                settings.auto_start_focus as i64,
                settings.week_starts_on,
                settings.timezone,
                settings.terminal_bell as i64,
                settings.left_pane_percent,
                settings.middle_pane_percent,
                Utc::now().timestamp_millis()
            ],
        )?;
        Ok(())
    }

    pub fn projects(&self, include_archived: bool) -> Result<Vec<Project>> {
        let sql = if include_archived {
            "SELECT id,name,description,color,status,sort_order,archived_at_ms FROM projects ORDER BY archived_at_ms IS NOT NULL,status,sort_order,lower(name)"
        } else {
            "SELECT id,name,description,color,status,sort_order,archived_at_ms FROM projects WHERE archived_at_ms IS NULL ORDER BY status,sort_order,lower(name)"
        };
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt.query_map([], project_from_row)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(Into::into)
    }

    pub fn create_project(&self, draft: &ProjectDraft) -> Result<String> {
        let name = draft.name.trim();
        if name.is_empty() {
            bail!("project name is required");
        }
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().timestamp_millis();
        self.conn.execute(
            "INSERT INTO projects(id,name,description,color,status,sort_order,created_at_ms,updated_at_ms)
             VALUES(?1,?2,?3,?4,?5,0,?6,?6)",
            params![id, name, draft.description.as_ref().and_then(|v| clean_optional(v.clone())),
                draft.color.as_ref().and_then(|v| clean_optional(v.clone())), draft.status.as_str(), now],
        ).context("could not create project; its name may already be in use")?;
        Ok(id)
    }

    pub fn update_project(&self, id: &str, draft: &ProjectDraft) -> Result<()> {
        let name = draft.name.trim();
        if name.is_empty() {
            bail!("project name is required");
        }
        let archived =
            (draft.status == ProjectStatus::Archived).then(|| Utc::now().timestamp_millis());
        self.conn.execute(
            "UPDATE projects SET name=?2,description=?3,color=?4,status=?5,archived_at_ms=?6,updated_at_ms=?7 WHERE id=?1",
            params![id, name, draft.description.as_ref().and_then(|v| clean_optional(v.clone())),
                draft.color.as_ref().and_then(|v| clean_optional(v.clone())), draft.status.as_str(), archived,
                Utc::now().timestamp_millis()],
        ).context("could not update project; its name may already be in use")?;
        Ok(())
    }

    pub fn archive_project(&self, id: &str) -> Result<()> {
        let now = Utc::now().timestamp_millis();
        self.conn.execute(
            "UPDATE projects SET status='archived',archived_at_ms=?2,updated_at_ms=?2 WHERE id=?1",
            params![id, now],
        )?;
        Ok(())
    }

    pub fn tasks(&self, project_id: Option<&str>, include_archived: bool) -> Result<Vec<Task>> {
        let mut sql = String::from(
            "SELECT id,project_id,title,description,status,priority,estimate_pomodoros,sort_order,archived_at_ms FROM tasks WHERE ",
        );
        sql.push_str(if project_id.is_some() {
            "project_id=?1"
        } else {
            "project_id IS NULL"
        });
        if !include_archived {
            sql.push_str(" AND archived_at_ms IS NULL");
        }
        sql.push_str(" ORDER BY archived_at_ms IS NOT NULL,status,sort_order,lower(title)");
        let mut stmt = self.conn.prepare(&sql)?;
        if let Some(id) = project_id {
            stmt.query_map([id], task_from_row)?
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(Into::into)
        } else {
            stmt.query_map([], task_from_row)?
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(Into::into)
        }
    }

    pub fn task(&self, id: &str) -> Result<Option<Task>> {
        self.conn.query_row(
            "SELECT id,project_id,title,description,status,priority,estimate_pomodoros,sort_order,archived_at_ms FROM tasks WHERE id=?1",
            [id], task_from_row,
        ).optional().map_err(Into::into)
    }

    pub fn create_task(&self, draft: &TaskDraft) -> Result<String> {
        validate_task_draft(draft)?;
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().timestamp_millis();
        self.conn.execute(
            "INSERT INTO tasks(id,project_id,title,description,status,priority,estimate_pomodoros,sort_order,created_at_ms,updated_at_ms,completed_at_ms)
             VALUES(?1,?2,?3,?4,?5,?6,?7,0,?8,?8,?9)",
            params![id,draft.project_id,draft.title.trim(),
                draft.description.as_ref().and_then(|v| clean_optional(v.clone())),draft.status.as_str(),
                draft.priority,draft.estimate_pomodoros,now,
                (draft.status == TaskStatus::Done).then_some(now)],
        ).context("could not create task; its title may already be in use")?;
        Ok(id)
    }

    pub fn update_task(&self, id: &str, draft: &TaskDraft) -> Result<()> {
        validate_task_draft(draft)?;
        let now = Utc::now().timestamp_millis();
        self.conn
            .execute(
                "UPDATE tasks SET project_id=?2,title=?3,description=?4,status=?5,priority=?6,
             estimate_pomodoros=?7,completed_at_ms=?8,updated_at_ms=?9 WHERE id=?1",
                params![
                    id,
                    draft.project_id,
                    draft.title.trim(),
                    draft
                        .description
                        .as_ref()
                        .and_then(|v| clean_optional(v.clone())),
                    draft.status.as_str(),
                    draft.priority,
                    draft.estimate_pomodoros,
                    (draft.status == TaskStatus::Done).then_some(now),
                    now
                ],
            )
            .context("could not update task; its title may already be in use")?;
        Ok(())
    }

    pub fn archive_task(&self, id: &str) -> Result<()> {
        let now = Utc::now().timestamp_millis();
        self.conn.execute(
            "UPDATE tasks SET archived_at_ms=?2,updated_at_ms=?2 WHERE id=?1",
            params![id, now],
        )?;
        Ok(())
    }

    pub fn start_focus(&mut self, focus: &NewFocus) -> Result<TimerEntry> {
        self.start_focus_at(focus, Utc::now().timestamp_millis())
    }

    pub fn start_focus_at(&mut self, focus: &NewFocus, now: i64) -> Result<TimerEntry> {
        let settings = self.settings()?;
        let duration = focus.duration_seconds.unwrap_or(settings.focus_seconds);
        if duration <= 0 {
            bail!("duration must be greater than zero");
        }
        let task = focus
            .task_id
            .as_deref()
            .map(|id| self.task(id))
            .transpose()?
            .flatten();
        if focus.task_id.is_some() && task.is_none() {
            bail!("selected task no longer exists");
        }
        let project_id = match (&focus.project_id, &task) {
            (Some(selected), Some(task)) if task.project_id.as_ref() != Some(selected) => {
                bail!("task does not belong to selected project")
            }
            (Some(selected), _) => Some(selected.clone()),
            (None, Some(task)) => task.project_id.clone(),
            (None, None) => None,
        };
        let entered_title = focus.title.clone().and_then(clean_optional);
        let entered_description = focus.description.clone().and_then(clean_optional);
        let title = if focus.override_task_text {
            entered_title
        } else {
            entered_title.or_else(|| task.as_ref().map(|task| task.title.clone()))
        };
        let description = if focus.override_task_text {
            entered_description
        } else {
            entered_description.or_else(|| task.as_ref().and_then(|task| task.description.clone()))
        };
        let id = Uuid::new_v4().to_string();
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO timer_entries(id,entry_type,status,project_id,task_id,title_snapshot,description_snapshot,
             planned_duration_seconds,paused_seconds,started_at_ms,last_resumed_at_ms,created_at_ms,updated_at_ms)
             VALUES(?1,'focus','running',?2,?3,?4,?5,?6,0,?7,?7,?7,?7)",
            params![id,project_id,focus.task_id,title,description,duration,now],
        ).context("a timer is already active")?;
        insert_event(&tx, &id, "started", now, None)?;
        tx.commit()?;
        self.entry(&id)?.context("new timer was not found")
    }

    pub fn start_break(&mut self, kind: EntryType) -> Result<TimerEntry> {
        self.start_break_at(kind, Utc::now().timestamp_millis())
    }

    pub fn start_break_at(&mut self, kind: EntryType, now: i64) -> Result<TimerEntry> {
        if kind == EntryType::Focus {
            bail!("break type required");
        }
        let settings = self.settings()?;
        let duration = match kind {
            EntryType::ShortBreak => settings.short_break_seconds,
            EntryType::LongBreak => settings.long_break_seconds,
            EntryType::Focus => unreachable!(),
        };
        let id = Uuid::new_v4().to_string();
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO timer_entries(id,entry_type,status,planned_duration_seconds,paused_seconds,
             started_at_ms,last_resumed_at_ms,created_at_ms,updated_at_ms)
             VALUES(?1,?2,'running',?3,0,?4,?4,?4,?4)",
            params![id,kind.as_str(),duration,now],
        ).context("a timer is already active")?;
        insert_event(&tx, &id, "started", now, None)?;
        tx.commit()?;
        self.entry(&id)?.context("new break was not found")
    }

    pub fn active_timer(&self) -> Result<Option<TimerEntry>> {
        self.conn.query_row(
            "SELECT id,entry_type,status,project_id,task_id,title_snapshot,description_snapshot,
             planned_duration_seconds,elapsed_seconds,paused_seconds,started_at_ms,last_resumed_at_ms,
             paused_at_ms,finished_at_ms FROM timer_entries WHERE status IN ('running','paused') LIMIT 1",
            [], timer_from_row,
        ).optional().map_err(Into::into)
    }

    pub fn entry(&self, id: &str) -> Result<Option<TimerEntry>> {
        self.conn.query_row(
            "SELECT id,entry_type,status,project_id,task_id,title_snapshot,description_snapshot,
             planned_duration_seconds,elapsed_seconds,paused_seconds,started_at_ms,last_resumed_at_ms,
             paused_at_ms,finished_at_ms FROM timer_entries WHERE id=?1",
            [id], timer_from_row,
        ).optional().map_err(Into::into)
    }

    pub fn pause(&mut self) -> Result<TimerEntry> {
        self.pause_at(Utc::now().timestamp_millis())
    }
    pub fn pause_at(&mut self, now: i64) -> Result<TimerEntry> {
        let active = self.active_timer()?.context("no active timer")?;
        if active.status != TimerStatus::Running {
            bail!("timer is already paused");
        }
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE timer_entries SET status='paused',paused_at_ms=?2,updated_at_ms=?2 WHERE id=?1",
            params![active.id, now],
        )?;
        insert_event(&tx, &active.id, "paused", now, None)?;
        tx.commit()?;
        self.entry(&active.id)?.context("timer disappeared")
    }

    pub fn resume(&mut self) -> Result<TimerEntry> {
        self.resume_at(Utc::now().timestamp_millis())
    }
    pub fn resume_at(&mut self, now: i64) -> Result<TimerEntry> {
        let active = self.active_timer()?.context("no active timer")?;
        if active.status != TimerStatus::Paused {
            bail!("timer is already running");
        }
        let paused_at = active
            .paused_at_ms
            .context("paused timer is missing paused_at")?;
        let added = ((now - paused_at) / 1000).max(0);
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE timer_entries SET status='running',paused_seconds=paused_seconds+?2,
                    paused_at_ms=NULL,last_resumed_at_ms=?3,updated_at_ms=?3 WHERE id=?1",
            params![active.id, added, now],
        )?;
        insert_event(&tx, &active.id, "resumed", now, None)?;
        tx.commit()?;
        self.entry(&active.id)?.context("timer disappeared")
    }

    pub fn complete_at(&mut self, now: i64, planned: bool) -> Result<TimerEntry> {
        self.finish_active(now, planned, TimerStatus::Completed)
    }

    pub fn cancel(&mut self) -> Result<TimerEntry> {
        self.cancel_at(Utc::now().timestamp_millis())
    }
    pub fn cancel_at(&mut self, now: i64) -> Result<TimerEntry> {
        self.finish_active(now, false, TimerStatus::Cancelled)
    }

    fn finish_active(
        &mut self,
        now: i64,
        planned: bool,
        status: TimerStatus,
    ) -> Result<TimerEntry> {
        let active = self.active_timer()?.context("no active timer")?;
        let mut elapsed = active.elapsed_at(now);
        let final_paused = active.paused_seconds
            + if active.status == TimerStatus::Paused {
                active
                    .paused_at_ms
                    .map(|paused| ((now - paused) / 1000).max(0))
                    .unwrap_or(0)
            } else {
                0
            };
        let mut finished = now;
        if planned {
            elapsed = active.planned_duration_seconds;
            finished = active.started_at_ms + (elapsed + active.paused_seconds) * 1000;
        }
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE timer_entries SET status=?2,elapsed_seconds=?3,finished_at_ms=?4,
             paused_seconds=?5,paused_at_ms=NULL,updated_at_ms=?4 WHERE id=?1",
            params![active.id, status.as_str(), elapsed, finished, final_paused],
        )?;
        insert_event(&tx, &active.id, status.as_str(), finished, None)?;
        tx.commit()?;
        self.entry(&active.id)?.context("timer disappeared")
    }

    pub fn completed_focus_count(&self) -> Result<i64> {
        self.conn.query_row("SELECT count(*) FROM timer_entries WHERE entry_type='focus' AND status='completed'", [], |row| row.get(0)).map_err(Into::into)
    }

    pub fn next_break_type(&self, settings: &Settings) -> Result<EntryType> {
        let count = self.completed_focus_count()?;
        Ok(if count > 0 && count % settings.long_break_every == 0 {
            EntryType::LongBreak
        } else {
            EntryType::ShortBreak
        })
    }

    pub fn entries_between(&self, start_ms: i64, end_ms: i64) -> Result<Vec<TimerEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT id,entry_type,status,project_id,task_id,title_snapshot,description_snapshot,
             planned_duration_seconds,elapsed_seconds,paused_seconds,started_at_ms,last_resumed_at_ms,
             paused_at_ms,finished_at_ms FROM timer_entries
             WHERE started_at_ms>=?1 AND started_at_ms<?2 ORDER BY started_at_ms,id")?;
        stmt.query_map(params![start_ms, end_ms], timer_from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(Into::into)
    }

    pub fn entries_for_day(&self, date: NaiveDate, settings: &Settings) -> Result<Vec<TimerEntry>> {
        let (start, end) = day_bounds(date, settings.timezone.as_deref())?;
        self.entries_between(start, end)
    }

    pub fn task_totals(&self, task_id: &str) -> Result<(i64, i64)> {
        self.conn
            .query_row(
                "SELECT count(*),coalesce(sum(elapsed_seconds),0) FROM timer_entries
             WHERE task_id=?1 AND entry_type='focus' AND status='completed'",
                [task_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(Into::into)
    }

    #[cfg(test)]
    pub fn raw(&self) -> &Connection {
        &self.conn
    }
}

fn project_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Project> {
    Ok(Project {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        color: row.get(3)?,
        status: ProjectStatus::parse(&row.get::<_, String>(4)?),
        archived_at_ms: row.get(6)?,
    })
}

fn task_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Task> {
    Ok(Task {
        id: row.get(0)?,
        project_id: row.get(1)?,
        title: row.get(2)?,
        description: row.get(3)?,
        status: TaskStatus::parse(&row.get::<_, String>(4)?),
        priority: row.get(5)?,
        estimate_pomodoros: row.get(6)?,
        archived_at_ms: row.get(8)?,
    })
}

fn timer_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<TimerEntry> {
    Ok(TimerEntry {
        id: row.get(0)?,
        entry_type: EntryType::parse(&row.get::<_, String>(1)?),
        status: TimerStatus::parse(&row.get::<_, String>(2)?),
        project_id: row.get(3)?,
        task_id: row.get(4)?,
        title: row.get(5)?,
        description: row.get(6)?,
        planned_duration_seconds: row.get(7)?,
        elapsed_seconds: row.get(8)?,
        paused_seconds: row.get(9)?,
        started_at_ms: row.get(10)?,
        last_resumed_at_ms: row.get(11)?,
        paused_at_ms: row.get(12)?,
        finished_at_ms: row.get(13)?,
    })
}

fn insert_event(
    tx: &rusqlite::Transaction<'_>,
    id: &str,
    kind: &str,
    now: i64,
    metadata: Option<&str>,
) -> Result<()> {
    tx.execute("INSERT INTO timer_events(timer_entry_id,event_type,occurred_at_ms,metadata_json) VALUES(?1,?2,?3,?4)", params![id,kind,now,metadata])?;
    Ok(())
}

fn validate_settings(value: &Settings) -> Result<()> {
    if value.focus_seconds <= 0 || value.short_break_seconds <= 0 || value.long_break_seconds <= 0 {
        bail!("timer durations must be positive");
    }
    if value.long_break_every <= 0 {
        bail!("long-break cadence must be positive");
    }
    if value.week_starts_on > 6 {
        bail!("week start must be between 0 and 6");
    }
    if !(10..=60).contains(&value.left_pane_percent)
        || !(15..=70).contains(&value.middle_pane_percent)
    {
        bail!("pane widths are out of range");
    }
    if u32::from(value.left_pane_percent) + u32::from(value.middle_pane_percent) > 85 {
        bail!("pane widths leave too little preview space");
    }
    if let Some(zone) = &value.timezone {
        zone.parse::<chrono_tz::Tz>()
            .map_err(|_| anyhow!("unknown IANA timezone: {zone}"))?;
    }
    Ok(())
}

fn validate_task_draft(value: &TaskDraft) -> Result<()> {
    if value.title.trim().is_empty() {
        bail!("task title is required");
    }
    if value.priority.is_some_and(|p| !(0..=4).contains(&p)) {
        bail!("priority must be between 0 and 4");
    }
    if value.estimate_pomodoros.is_some_and(|v| v < 0) {
        bail!("estimate cannot be negative");
    }
    Ok(())
}

pub fn day_bounds(date: NaiveDate, timezone: Option<&str>) -> Result<(i64, i64)> {
    let start = date.and_hms_opt(0, 0, 0).context("invalid date")?;
    let end = date
        .succ_opt()
        .context("date is out of range")?
        .and_hms_opt(0, 0, 0)
        .context("invalid date")?;
    if let Some(zone) = timezone {
        let zone = zone
            .parse::<chrono_tz::Tz>()
            .map_err(|_| anyhow!("unknown IANA timezone: {zone}"))?;
        Ok((
            resolve_local(&zone, start)?.timestamp_millis(),
            resolve_local(&zone, end)?.timestamp_millis(),
        ))
    } else {
        Ok((
            resolve_local(&Local, start)?.timestamp_millis(),
            resolve_local(&Local, end)?.timestamp_millis(),
        ))
    }
}

fn resolve_local<T: TimeZone>(zone: &T, mut local: NaiveDateTime) -> Result<chrono::DateTime<T>> {
    for _ in 0..180 {
        match zone.from_local_datetime(&local) {
            LocalResult::Single(value) => return Ok(value),
            LocalResult::Ambiguous(early, _) => return Ok(early),
            LocalResult::None => local += chrono::Duration::minutes(1),
        }
    }
    bail!("could not resolve local time")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(1);

    fn test_db() -> Database {
        let path = std::env::temp_dir().join(format!(
            "pomo-test-{}-{}.db",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        Database::open(path).unwrap()
    }

    #[test]
    fn initializes_pragmas_and_defaults() {
        let db = test_db();
        assert_eq!(
            db.raw()
                .query_row("PRAGMA foreign_keys", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            1
        );
        assert_eq!(
            db.raw()
                .query_row("PRAGMA busy_timeout", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            3000
        );
        let settings = db.settings().unwrap();
        assert_eq!(settings.focus_seconds, 1500);
        assert_eq!(settings.short_break_seconds, 300);
        assert_eq!(settings.week_starts_on, 1);
    }

    #[test]
    fn supports_all_focus_metadata_combinations() {
        for focus in [
            NewFocus::default(),
            NewFocus {
                title: Some("Title".into()),
                ..NewFocus::default()
            },
            NewFocus {
                description: Some("Description".into()),
                ..NewFocus::default()
            },
            NewFocus {
                title: Some("Title".into()),
                description: Some("Description".into()),
                ..NewFocus::default()
            },
        ] {
            let mut db = test_db();
            let entry = db.start_focus_at(&focus, 1_000_000).unwrap();
            assert_eq!(entry.title, focus.title);
            assert_eq!(entry.description, focus.description);
        }
    }

    #[test]
    fn project_task_snapshots_and_agreement() {
        let mut db = test_db();
        let project = db
            .create_project(&ProjectDraft {
                name: "Pomo".into(),
                description: None,
                color: None,
                status: ProjectStatus::Active,
            })
            .unwrap();
        let task = db
            .create_task(&TaskDraft {
                project_id: Some(project.clone()),
                title: "Design".into(),
                description: Some("Schema".into()),
                status: TaskStatus::Todo,
                priority: Some(2),
                estimate_pomodoros: Some(3),
            })
            .unwrap();
        let entry = db
            .start_focus_at(
                &NewFocus {
                    task_id: Some(task.clone()),
                    ..NewFocus::default()
                },
                10_000,
            )
            .unwrap();
        assert_eq!(entry.project_id.as_deref(), Some(project.as_str()));
        assert_eq!(entry.title.as_deref(), Some("Design"));
        db.cancel_at(20_000).unwrap();
        let other = db
            .create_project(&ProjectDraft {
                name: "Other".into(),
                description: None,
                color: None,
                status: ProjectStatus::Active,
            })
            .unwrap();
        assert!(
            db.start_focus_at(
                &NewFocus {
                    project_id: Some(other),
                    task_id: Some(task),
                    ..NewFocus::default()
                },
                30_000
            )
            .is_err()
        );
    }

    #[test]
    fn task_text_can_be_inherited_or_explicitly_cleared_for_one_session() {
        let mut db = test_db();
        let task = db
            .create_task(&TaskDraft {
                project_id: None,
                title: "Saved title".into(),
                description: Some("Saved description".into()),
                status: TaskStatus::Todo,
                priority: None,
                estimate_pomodoros: None,
            })
            .unwrap();
        let inherited = db
            .start_focus_at(
                &NewFocus {
                    task_id: Some(task.clone()),
                    ..NewFocus::default()
                },
                1_000,
            )
            .unwrap();
        assert_eq!(inherited.title.as_deref(), Some("Saved title"));
        assert_eq!(inherited.description.as_deref(), Some("Saved description"));
        db.cancel_at(2_000).unwrap();
        let cleared = db
            .start_focus_at(
                &NewFocus {
                    task_id: Some(task),
                    override_task_text: true,
                    ..NewFocus::default()
                },
                3_000,
            )
            .unwrap();
        assert!(cleared.title.is_none());
        assert!(cleared.description.is_none());
    }

    #[test]
    fn pause_resume_and_finish_math() {
        let mut db = test_db();
        db.start_focus_at(
            &NewFocus {
                duration_seconds: Some(100),
                ..NewFocus::default()
            },
            1_000_000,
        )
        .unwrap();
        let paused = db.pause_at(1_010_000).unwrap();
        assert_eq!(paused.elapsed_at(9_000_000), 10);
        let resumed = db.resume_at(1_030_000).unwrap();
        assert_eq!(resumed.paused_seconds, 20);
        let done = db.complete_at(1_050_000, false).unwrap();
        assert_eq!(done.elapsed_seconds, Some(30));
        assert_eq!(done.status, TimerStatus::Completed);
    }

    #[test]
    fn single_active_timer_is_enforced() {
        let mut db = test_db();
        db.start_focus_at(&NewFocus::default(), 1_000).unwrap();
        assert!(db.start_focus_at(&NewFocus::default(), 2_000).is_err());
        db.cancel_at(3_000).unwrap();
        assert!(db.start_focus_at(&NewFocus::default(), 4_000).is_ok());
    }

    #[test]
    fn single_active_timer_is_enforced_across_connections() {
        let path = std::env::temp_dir().join(format!(
            "pomo-race-{}-{}.db",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let mut first = Database::open(&path).unwrap();
        let mut second = Database::open(&path).unwrap();
        first.start_focus_at(&NewFocus::default(), 1_000).unwrap();
        assert!(second.start_focus_at(&NewFocus::default(), 1_001).is_err());
        assert_eq!(second.active_timer().unwrap().unwrap().started_at_ms, 1_000);
    }

    #[test]
    fn live_names_are_scoped_and_case_insensitively_unique() {
        let db = test_db();
        let project = db
            .create_project(&ProjectDraft {
                name: "Pomo".into(),
                description: None,
                color: None,
                status: ProjectStatus::Active,
            })
            .unwrap();
        assert!(
            db.create_project(&ProjectDraft {
                name: "pOmO".into(),
                description: None,
                color: None,
                status: ProjectStatus::Active
            })
            .is_err()
        );
        db.archive_project(&project).unwrap();
        let replacement = db
            .create_project(&ProjectDraft {
                name: "POMO".into(),
                description: None,
                color: None,
                status: ProjectStatus::Active,
            })
            .unwrap();
        let loose = TaskDraft {
            project_id: None,
            title: "Design".into(),
            description: None,
            status: TaskStatus::Todo,
            priority: None,
            estimate_pomodoros: None,
        };
        db.create_task(&loose).unwrap();
        assert!(
            db.create_task(&TaskDraft {
                title: "design".into(),
                ..loose.clone()
            })
            .is_err()
        );
        let scoped = TaskDraft {
            project_id: Some(replacement),
            title: "Design".into(),
            ..loose
        };
        assert!(db.create_task(&scoped).is_ok());
    }

    #[test]
    fn invalid_settings_are_rejected_without_overwriting_valid_values() {
        let db = test_db();
        let original = db.settings().unwrap();
        let mut invalid = original.clone();
        invalid.focus_seconds = 0;
        assert!(db.save_settings(&invalid).is_err());
        assert_eq!(db.settings().unwrap().focus_seconds, original.focus_seconds);
        let mut invalid_zone = original.clone();
        invalid_zone.timezone = Some("Mars/Olympus".into());
        assert!(db.save_settings(&invalid_zone).is_err());
    }

    #[test]
    fn history_snapshots_survive_catalog_changes() {
        let mut db = test_db();
        let project = db
            .create_project(&ProjectDraft {
                name: "Original".into(),
                description: None,
                color: None,
                status: ProjectStatus::Active,
            })
            .unwrap();
        let task = db
            .create_task(&TaskDraft {
                project_id: Some(project.clone()),
                title: "Old title".into(),
                description: Some("Old description".into()),
                status: TaskStatus::Todo,
                priority: None,
                estimate_pomodoros: None,
            })
            .unwrap();
        let entry = db
            .start_focus_at(
                &NewFocus {
                    task_id: Some(task.clone()),
                    ..NewFocus::default()
                },
                10_000,
            )
            .unwrap();
        db.complete_at(20_000, false).unwrap();
        db.update_task(
            &task,
            &TaskDraft {
                project_id: Some(project.clone()),
                title: "New title".into(),
                description: Some("New description".into()),
                status: TaskStatus::Done,
                priority: None,
                estimate_pomodoros: None,
            },
        )
        .unwrap();
        db.archive_task(&task).unwrap();
        db.archive_project(&project).unwrap();
        let historical = db.entry(&entry.id).unwrap().unwrap();
        assert_eq!(historical.title.as_deref(), Some("Old title"));
        assert_eq!(historical.description.as_deref(), Some("Old description"));
    }

    #[test]
    fn transitions_append_audit_events_and_final_pause_time() {
        let mut db = test_db();
        let entry = db.start_focus_at(&NewFocus::default(), 1_000).unwrap();
        db.pause_at(11_000).unwrap();
        db.resume_at(21_000).unwrap();
        db.pause_at(31_000).unwrap();
        let done = db.complete_at(41_000, false).unwrap();
        assert_eq!(done.elapsed_seconds, Some(20));
        assert_eq!(done.paused_seconds, 20);
        let events: i64 = db
            .raw()
            .query_row(
                "SELECT count(*) FROM timer_events WHERE timer_entry_id=?1",
                [entry.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(events, 5);
    }

    #[test]
    fn long_break_counts_only_completed_focuses() {
        let mut db = test_db();
        let mut settings = db.settings().unwrap();
        settings.long_break_every = 2;
        db.start_focus_at(&NewFocus::default(), 1_000).unwrap();
        db.cancel_at(2_000).unwrap();
        assert_eq!(
            db.next_break_type(&settings).unwrap(),
            EntryType::ShortBreak
        );
        for start in [3_000, 5_000] {
            db.start_focus_at(&NewFocus::default(), start).unwrap();
            db.complete_at(start + 1_000, false).unwrap();
        }
        assert_eq!(db.next_break_type(&settings).unwrap(), EntryType::LongBreak);
    }

    #[test]
    fn break_entries_have_meaningful_display_titles() {
        let mut db = test_db();
        let short = db.start_break_at(EntryType::ShortBreak, 1_000).unwrap();
        assert_eq!(short.display_title(), "Short break");
        db.cancel_at(2_000).unwrap();
        let long = db.start_break_at(EntryType::LongBreak, 3_000).unwrap();
        assert_eq!(long.display_title(), "Long break");
    }

    #[test]
    fn timezone_day_bounds_cover_dst_days() {
        let spring = day_bounds(
            NaiveDate::from_ymd_opt(2026, 3, 8).unwrap(),
            Some("America/New_York"),
        )
        .unwrap();
        let fall = day_bounds(
            NaiveDate::from_ymd_opt(2026, 11, 1).unwrap(),
            Some("America/New_York"),
        )
        .unwrap();
        assert_eq!((spring.1 - spring.0) / 3_600_000, 23);
        assert_eq!((fall.1 - fall.0) / 3_600_000, 25);
    }
}
