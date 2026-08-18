use chrono::{DateTime, Local, TimeZone, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProjectStatus {
    Active,
    Paused,
    Completed,
    Archived,
}

impl ProjectStatus {
    pub const ALL: [Self; 4] = [Self::Active, Self::Paused, Self::Completed, Self::Archived];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Archived => "archived",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Archived => "archived",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "paused" => Self::Paused,
            "completed" => Self::Completed,
            "archived" => Self::Archived,
            _ => Self::Active,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskStatus {
    Backlog,
    Todo,
    InProgress,
    Done,
    Cancelled,
}

impl TaskStatus {
    pub const ALL: [Self; 5] = [
        Self::Backlog,
        Self::Todo,
        Self::InProgress,
        Self::Done,
        Self::Cancelled,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Backlog => "backlog",
            Self::Todo => "todo",
            Self::InProgress => "in_progress",
            Self::Done => "done",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Backlog => "backlog",
            Self::Todo => "todo",
            Self::InProgress => "in progress",
            Self::Done => "done",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "backlog" => Self::Backlog,
            "in_progress" => Self::InProgress,
            "done" => Self::Done,
            "cancelled" => Self::Cancelled,
            _ => Self::Todo,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryType {
    Focus,
    ShortBreak,
    LongBreak,
}

impl EntryType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Focus => "focus",
            Self::ShortBreak => "short_break",
            Self::LongBreak => "long_break",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Focus => "Focus",
            Self::ShortBreak => "Short break",
            Self::LongBreak => "Long break",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "short_break" => Self::ShortBreak,
            "long_break" => Self::LongBreak,
            _ => Self::Focus,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerStatus {
    Running,
    Paused,
    Completed,
    Cancelled,
}

impl TimerStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "paused" => Self::Paused,
            "completed" => Self::Completed,
            "cancelled" => Self::Cancelled,
            _ => Self::Running,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Settings {
    pub focus_seconds: i64,
    pub short_break_seconds: i64,
    pub long_break_seconds: i64,
    pub long_break_every: i64,
    pub auto_start_break: bool,
    pub auto_start_focus: bool,
    pub week_starts_on: u32,
    pub timezone: Option<String>,
    pub terminal_bell: bool,
    pub left_pane_percent: u16,
    pub middle_pane_percent: u16,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            focus_seconds: 25 * 60,
            short_break_seconds: 5 * 60,
            long_break_seconds: 15 * 60,
            long_break_every: 4,
            auto_start_break: false,
            auto_start_focus: false,
            week_starts_on: 1,
            timezone: None,
            terminal_bell: true,
            left_pane_percent: 22,
            middle_pane_percent: 38,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub color: Option<String>,
    pub status: ProjectStatus,
    pub archived_at_ms: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct Task {
    pub id: String,
    pub project_id: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub status: TaskStatus,
    pub priority: Option<i64>,
    pub estimate_pomodoros: Option<i64>,
    pub archived_at_ms: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct TimerEntry {
    pub id: String,
    pub entry_type: EntryType,
    pub status: TimerStatus,
    pub project_id: Option<String>,
    pub task_id: Option<String>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub planned_duration_seconds: i64,
    pub elapsed_seconds: Option<i64>,
    pub paused_seconds: i64,
    pub started_at_ms: i64,
    pub last_resumed_at_ms: Option<i64>,
    pub paused_at_ms: Option<i64>,
    pub finished_at_ms: Option<i64>,
}

impl TimerEntry {
    pub fn elapsed_at(&self, now_ms: i64) -> i64 {
        match self.status {
            TimerStatus::Completed | TimerStatus::Cancelled => self.elapsed_seconds.unwrap_or(0),
            TimerStatus::Paused => self
                .paused_at_ms
                .map(|paused| (paused - self.started_at_ms) / 1000 - self.paused_seconds)
                .unwrap_or(0)
                .max(0),
            TimerStatus::Running => {
                ((now_ms - self.started_at_ms) / 1000 - self.paused_seconds).max(0)
            }
        }
    }

    pub fn remaining_at(&self, now_ms: i64) -> i64 {
        (self.planned_duration_seconds - self.elapsed_at(now_ms)).max(0)
    }

    pub fn is_active(&self) -> bool {
        matches!(self.status, TimerStatus::Running | TimerStatus::Paused)
    }

    pub fn display_title(&self) -> &str {
        self.title.as_deref().unwrap_or(match self.entry_type {
            EntryType::Focus => "Untitled",
            EntryType::ShortBreak => "Short break",
            EntryType::LongBreak => "Long break",
        })
    }
}

#[derive(Debug, Clone, Default)]
pub struct NewFocus {
    pub project_id: Option<String>,
    pub task_id: Option<String>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub override_task_text: bool,
    pub duration_seconds: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct ProjectDraft {
    pub name: String,
    pub description: Option<String>,
    pub color: Option<String>,
    pub status: ProjectStatus,
}

#[derive(Debug, Clone)]
pub struct TaskDraft {
    pub project_id: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub status: TaskStatus,
    pub priority: Option<i64>,
    pub estimate_pomodoros: Option<i64>,
}

pub fn clean_optional(value: impl Into<String>) -> Option<String> {
    let value = value.into();
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

pub fn format_duration(total_seconds: i64) -> String {
    let seconds = total_seconds.max(0);
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let secs = seconds % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes:02}:{secs:02}")
    }
}

pub fn format_clock(timestamp_ms: i64, timezone: Option<&str>) -> String {
    let Some(utc) = Utc.timestamp_millis_opt(timestamp_ms).single() else {
        return "--:--".to_owned();
    };
    if let Some(zone) = timezone.and_then(|name| name.parse::<chrono_tz::Tz>().ok()) {
        utc.with_timezone(&zone).format("%H:%M").to_string()
    } else {
        DateTime::<Local>::from(utc).format("%H:%M").to_string()
    }
}
