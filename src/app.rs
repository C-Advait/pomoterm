use std::{cmp::min, time::Instant};

use anyhow::{Context, Result, bail};
use chrono::{Local, NaiveDate, Utc};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;

use crate::{
    db::{Database, day_bounds},
    model::{
        EntryType, NewFocus, Project, ProjectDraft, ProjectStatus, Settings, Task, TaskDraft,
        TaskStatus, TimerEntry, TimerStatus, clean_optional,
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Today,
    Projects,
    Calendar,
    Settings,
}

impl Route {
    pub fn label(self) -> &'static str {
        match self {
            Self::Today => "Today",
            Self::Projects => "Projects",
            Self::Calendar => "Calendar",
            Self::Settings => "Settings",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Left,
    Middle,
    Right,
}

impl Pane {
    fn next(self) -> Self {
        match self {
            Self::Left => Self::Middle,
            Self::Middle => Self::Right,
            Self::Right => Self::Left,
        }
    }
    fn previous(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Middle => Self::Left,
            Self::Right => Self::Middle,
        }
    }

    fn inward(self) -> Self {
        match self {
            Self::Left => Self::Middle,
            Self::Middle | Self::Right => Self::Right,
        }
    }

    fn outward(self) -> Self {
        match self {
            Self::Right => Self::Middle,
            Self::Middle | Self::Left => Self::Left,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarMode {
    Month,
    Week,
    Day,
    Agenda,
}

impl CalendarMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Month => "Month",
            Self::Week => "Week",
            Self::Day => "Day",
            Self::Agenda => "Agenda",
        }
    }
}

#[derive(Debug, Clone)]
pub struct QuickStartForm {
    pub field: usize,
    pub cursor: usize,
    pub project_index: usize,
    pub task_index: usize,
    pub title: String,
    pub description: String,
    pub duration: String,
}

#[derive(Debug, Clone)]
pub struct ProjectForm {
    pub id: Option<String>,
    pub field: usize,
    pub cursor: usize,
    pub name: String,
    pub description: String,
    pub color: String,
    pub status_index: usize,
}

#[derive(Debug, Clone)]
pub struct TaskForm {
    pub id: Option<String>,
    pub field: usize,
    pub cursor: usize,
    pub project_index: usize,
    pub title: String,
    pub description: String,
    pub status_index: usize,
    pub priority: String,
    pub estimate: String,
}

#[derive(Debug, Clone)]
pub enum ConfirmAction {
    CancelTimer,
    ArchiveProject(String),
    ArchiveTask(String),
}

#[derive(Debug, Clone)]
pub enum Modal {
    QuickStart(QuickStartForm),
    Project(ProjectForm),
    Task(TaskForm),
    Confirm {
        title: String,
        action: ConfirmAction,
    },
    BreakOffer(EntryType),
    Recovery(TimerEntry),
    JumpDate(String),
    Palette {
        query: String,
        selected: usize,
    },
    Commands,
    EntryDetail(TimerEntry),
    Timezone(String),
    Command(String),
}

#[derive(Debug, Clone, Copy)]
pub enum CommandAction {
    Start,
    Navigate(Route),
    ToggleTimer,
    CompleteTimer,
    CancelOrArchive,
    Add,
    Edit,
    Filter,
    CalendarMode(CalendarMode),
    CalendarPrevious,
    CalendarNext,
    CalendarToday,
    JumpDate,
}

#[derive(Debug, Clone, Copy)]
pub struct CommandSpec {
    pub label: &'static str,
    pub key: &'static str,
    pub group: &'static str,
    pub context: CommandContext,
    pub action: CommandAction,
}

#[derive(Debug, Clone, Copy)]
pub enum CommandContext {
    Global,
    ActiveTimer,
    WorkOrTimer,
    Projects,
    Lists,
    Calendar,
}

impl CommandSpec {
    pub fn available(self, app: &App) -> bool {
        match self.context {
            CommandContext::Global => true,
            CommandContext::ActiveTimer => {
                app.route == Route::Today && app.pane == Pane::Right && app.active.is_some()
            }
            CommandContext::WorkOrTimer => {
                app.route == Route::Projects || (app.route == Route::Today && app.active.is_some())
            }
            CommandContext::Projects => app.route == Route::Projects,
            CommandContext::Lists => {
                matches!(app.route, Route::Today | Route::Projects)
                    && matches!(app.pane, Pane::Left | Pane::Middle)
            }
            CommandContext::Calendar => app.route == Route::Calendar,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Divider {
    Left,
    Middle,
}

#[derive(Debug, Clone)]
pub enum HitAction {
    Navigate(Route),
    Focus(Pane),
    SelectProject(usize),
    SelectTodayScope(usize),
    SelectTask(usize),
    OpenEntry(String),
    OpenDate(NaiveDate),
    CalendarPrevious,
    CalendarNext,
    CalendarMode(CalendarMode),
    SelectSetting(usize),
    FormField(usize),
    Divider(Divider),
    Commands,
    Start,
    Add,
    AddTask,
    Edit,
    Archive,
    ToggleTimer,
    CompleteTimer,
    CancelTimer,
    SubmitModal,
    AlternateModal,
    CloseModal,
}

#[derive(Debug, Clone)]
pub struct HitRegion {
    pub rect: Rect,
    pub action: HitAction,
}

impl HitRegion {
    pub fn contains(&self, x: u16, y: u16) -> bool {
        x >= self.rect.x
            && x < self.rect.x.saturating_add(self.rect.width)
            && y >= self.rect.y
            && y < self.rect.y.saturating_add(self.rect.height)
    }
}

pub struct App {
    pub db: Database,
    pub settings: Settings,
    pub route: Route,
    pub pane: Pane,
    pub projects: Vec<Project>,
    pub project_index: usize,
    pub today_scope_index: usize,
    pub tasks: Vec<Task>,
    pub task_index: usize,
    pub today_entries: Vec<TimerEntry>,
    pub history_entries: Vec<TimerEntry>,
    pub entry_index: usize,
    pub active: Option<TimerEntry>,
    pub calendar_date: NaiveDate,
    pub calendar_mode: CalendarMode,
    pub calendar_hour: u16,
    pub setting_index: usize,
    pub modal: Option<Modal>,
    pub quick_tasks: Vec<Task>,
    pub filter: Option<String>,
    pub filter_editing: bool,
    pub pending_g: bool,
    pub message: Option<String>,
    pub should_ring: bool,
    pub hit_regions: Vec<HitRegion>,
    pub content_rect: Rect,
    pub dragging: Option<Divider>,
    active_anchor_id: Option<String>,
    active_anchor_elapsed: i64,
    active_anchor: Instant,
}

impl App {
    pub fn new(db: Database) -> Result<Self> {
        let settings = db.settings()?;
        let date = today(&settings);
        let mut app = Self {
            db,
            settings,
            route: Route::Today,
            pane: Pane::Left,
            projects: Vec::new(),
            project_index: 0,
            today_scope_index: 0,
            tasks: Vec::new(),
            task_index: 0,
            today_entries: Vec::new(),
            history_entries: Vec::new(),
            entry_index: 0,
            active: None,
            calendar_date: date,
            calendar_mode: CalendarMode::Month,
            calendar_hour: 8,
            setting_index: 0,
            modal: None,
            quick_tasks: Vec::new(),
            filter: None,
            filter_editing: false,
            pending_g: false,
            message: None,
            should_ring: false,
            hit_regions: Vec::new(),
            content_rect: Rect::default(),
            dragging: None,
            active_anchor_id: None,
            active_anchor_elapsed: 0,
            active_anchor: Instant::now(),
        };
        app.refresh()?;
        if app.active.is_some() {
            app.pane = Pane::Right;
        }
        if let Some(active) = &app.active
            && active.status == TimerStatus::Running
            && active.remaining_at(Utc::now().timestamp_millis()) == 0
        {
            app.modal = Some(Modal::Recovery(active.clone()));
        }
        Ok(app)
    }

    pub fn refresh(&mut self) -> Result<()> {
        self.settings = self.db.settings()?;
        self.projects = self.db.projects(true)?;
        self.project_index = min(self.project_index, self.projects.len());
        self.today_scope_index = min(self.today_scope_index, self.projects.len() + 1);
        self.reload_tasks()?;
        let date = today(&self.settings);
        self.today_entries = self.db.entries_for_day(date, &self.settings)?;
        self.load_history()?;
        let next_active = self.db.active_timer()?;
        if let Some(timer) = &next_active {
            if timer.status == TimerStatus::Running
                && self.active_anchor_id.as_deref() != Some(&timer.id)
            {
                self.active_anchor_id = Some(timer.id.clone());
                self.active_anchor_elapsed = timer.elapsed_at(Utc::now().timestamp_millis());
                self.active_anchor = Instant::now();
            } else if timer.status != TimerStatus::Running {
                self.active_anchor_id = None;
            }
        } else {
            self.active_anchor_id = None;
        }
        self.active = next_active;
        Ok(())
    }

    pub fn active_elapsed(&self) -> Option<i64> {
        let timer = self.active.as_ref()?;
        Some(
            if timer.status == TimerStatus::Running
                && self.active_anchor_id.as_deref() == Some(&timer.id)
            {
                self.active_anchor_elapsed + self.active_anchor.elapsed().as_secs() as i64
            } else {
                timer.elapsed_at(Utc::now().timestamp_millis())
            },
        )
    }

    pub fn active_remaining(&self) -> Option<i64> {
        let timer = self.active.as_ref()?;
        Some((timer.planned_duration_seconds - self.active_elapsed()?).max(0))
    }

    pub fn load_history(&mut self) -> Result<()> {
        let start_date = self.calendar_date - chrono::Duration::days(100);
        let end_date = self.calendar_date + chrono::Duration::days(45);
        let (start, _) = day_bounds(start_date, self.settings.timezone.as_deref())?;
        let (_, end) = day_bounds(end_date, self.settings.timezone.as_deref())?;
        self.history_entries = self.db.entries_between(start, end)?;
        let entry_count = match self.calendar_mode {
            CalendarMode::Day => self.timeline_entries_on_selected_day().len(),
            CalendarMode::Agenda => self.agenda_entries().len(),
            _ => self.entries_on_selected_day().len(),
        };
        self.entry_index = min(self.entry_index, entry_count.saturating_sub(1));
        Ok(())
    }

    pub fn selected_project_id(&self) -> Option<&str> {
        self.project_index
            .checked_sub(1)
            .and_then(|index| self.projects.get(index))
            .map(|project| project.id.as_str())
    }

    pub fn selected_project(&self) -> Option<&Project> {
        self.project_index
            .checked_sub(1)
            .and_then(|index| self.projects.get(index))
    }

    pub fn selected_task(&self) -> Option<&Task> {
        self.tasks.get(self.task_index)
    }

    pub fn today_visible_entries(&self) -> Vec<TimerEntry> {
        let mut entries = match self.today_scope_index {
            0 => self.today_entries.clone(),
            1 => self
                .today_entries
                .iter()
                .filter(|entry| entry.project_id.is_none())
                .cloned()
                .collect(),
            scope => {
                let project = self
                    .projects
                    .get(scope - 2)
                    .map(|project| project.id.as_str());
                self.today_entries
                    .iter()
                    .filter(|entry| entry.project_id.as_deref() == project)
                    .cloned()
                    .collect()
            }
        };
        if self.pane == Pane::Middle
            && let Some(query) = self.filter.as_deref()
        {
            let query = query.to_lowercase();
            entries.retain(|entry| {
                entry.display_title().to_lowercase().contains(&query)
                    || entry
                        .description
                        .as_deref()
                        .is_some_and(|description| description.to_lowercase().contains(&query))
            });
        }
        entries
    }

    pub fn visible_projects(&self) -> Vec<(usize, &Project)> {
        self.projects
            .iter()
            .enumerate()
            .filter(|(_, project)| {
                (self.pane != Pane::Left)
                    || self.filter.as_deref().is_none_or(|query| {
                        project.name.to_lowercase().contains(&query.to_lowercase())
                    })
            })
            .collect()
    }

    pub fn visible_today_scopes(&self) -> Vec<(usize, String, bool)> {
        let mut rows = vec![
            (0, "All work".to_owned(), false),
            (1, "Loose work".to_owned(), false),
        ];
        rows.extend(self.projects.iter().enumerate().map(|(index, project)| {
            (
                index + 2,
                format!(
                    "{}  {}",
                    project.name,
                    if project.archived_at_ms.is_some() {
                        "archived"
                    } else {
                        project.status.label()
                    }
                ),
                project.archived_at_ms.is_some(),
            )
        }));
        if self.pane == Pane::Left
            && let Some(query) = self.filter.as_deref()
        {
            let query = query.to_lowercase();
            rows.retain(|(_, label, _)| label.to_lowercase().contains(&query));
        }
        rows
    }

    pub fn visible_tasks(&self) -> Vec<(usize, &Task)> {
        self.tasks
            .iter()
            .enumerate()
            .filter(|(_, task)| {
                (self.pane != Pane::Middle)
                    || self.filter.as_deref().is_none_or(|query| {
                        task.title.to_lowercase().contains(&query.to_lowercase())
                    })
            })
            .collect()
    }

    fn reload_tasks(&mut self) -> Result<()> {
        self.tasks = self.db.tasks(self.selected_project_id(), true)?;
        self.task_index = min(self.task_index, self.tasks.len().saturating_sub(1));
        Ok(())
    }

    fn reload_quick_tasks(&mut self, project_index: usize) -> Result<()> {
        let project = project_index
            .checked_sub(1)
            .and_then(|index| self.projects.get(index))
            .map(|project| project.id.as_str());
        self.quick_tasks = self.db.tasks(project, false)?;
        Ok(())
    }

    pub fn entries_on_selected_day(&self) -> Vec<&TimerEntry> {
        let Ok((start, end)) = day_bounds(self.calendar_date, self.settings.timezone.as_deref())
        else {
            return Vec::new();
        };
        self.history_entries
            .iter()
            .filter(|entry| entry.started_at_ms >= start && entry.started_at_ms < end)
            .collect()
    }

    pub fn timeline_entries_on_selected_day(&self) -> Vec<&TimerEntry> {
        let Ok((start, end)) = day_bounds(self.calendar_date, self.settings.timezone.as_deref())
        else {
            return Vec::new();
        };
        self.history_entries
            .iter()
            .filter(|entry| {
                let finish = entry
                    .finished_at_ms
                    .unwrap_or(entry.started_at_ms + entry.planned_duration_seconds * 1000);
                entry.started_at_ms < end && finish > start
            })
            .collect()
    }

    pub fn agenda_entries(&self) -> Vec<&TimerEntry> {
        let first = self.calendar_date - chrono::Duration::days(3);
        let last = self.calendar_date + chrono::Duration::days(4);
        let Ok((start, _)) = day_bounds(first, self.settings.timezone.as_deref()) else {
            return Vec::new();
        };
        let Ok((_, end)) = day_bounds(last, self.settings.timezone.as_deref()) else {
            return Vec::new();
        };
        self.history_entries
            .iter()
            .filter(|entry| entry.started_at_ms >= start && entry.started_at_ms < end)
            .collect()
    }

    pub fn open_quick_start(&mut self) -> Result<()> {
        if self.active.is_some() {
            self.message = Some("A timer is already active".into());
            return Ok(());
        }
        let project_index = if self.route == Route::Today {
            match self.today_scope_index {
                1 => 0,
                scope if scope >= 2 => scope - 1,
                _ => self.project_index.min(self.projects.len()),
            }
        } else {
            self.project_index.min(self.projects.len())
        };
        self.reload_quick_tasks(project_index)?;
        self.modal = Some(Modal::QuickStart(QuickStartForm {
            field: 0,
            cursor: 0,
            project_index,
            task_index: 0,
            title: String::new(),
            description: String::new(),
            duration: format!("{}m", self.settings.focus_seconds / 60),
        }));
        Ok(())
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> Result<bool> {
        self.message = None;
        if self.modal.is_some() {
            return self.handle_modal_key(key);
        }
        if self.pending_g {
            self.pending_g = false;
            if let KeyCode::Char(destination) = key.code {
                let sequence = format!("g {destination}");
                if let Some(command) = COMMANDS.iter().find(|command| command.key == sequence) {
                    self.execute_command_action(command.action)?;
                    return Ok(false);
                }
            }
            self.message = Some("Unknown go command".into());
            return Ok(false);
        }
        if self.filter_editing {
            return self.handle_filter_key(key);
        }
        let registered_key = match key.code {
            KeyCode::Char(character) => Some(character.to_string()),
            _ => None,
        };
        if let Some(command) = registered_key.as_deref().and_then(|key| {
            COMMANDS
                .iter()
                .find(|command| command.key == key && command.available(self))
        }) {
            self.execute_command_action(command.action)?;
            return Ok(false);
        }
        match key.code {
            KeyCode::Char('q') => return Ok(true),
            KeyCode::Tab if key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.pane = self.pane.previous()
            }
            KeyCode::BackTab => self.pane = self.pane.previous(),
            KeyCode::Tab => self.pane = self.pane.next(),
            KeyCode::Char('g') => self.pending_g = true,
            KeyCode::Char('?') => self.open_palette(),
            KeyCode::Char(' ')
                if self.route == Route::Today
                    && self.pane == Pane::Right
                    && self.active.is_some() =>
            {
                self.toggle_pause()?
            }
            KeyCode::Char(' ') => self.modal = Some(Modal::Commands),
            KeyCode::Char(':') => self.modal = Some(Modal::Command(String::new())),
            KeyCode::Up | KeyCode::Char('k') => self.move_selection(-1)?,
            KeyCode::Down | KeyCode::Char('j') => self.move_selection(1)?,
            KeyCode::Left | KeyCode::Char('h') => self.move_horizontal(-1)?,
            KeyCode::Right | KeyCode::Char('l') => self.move_horizontal(1)?,
            KeyCode::Enter => self.open_selected()?,
            KeyCode::Esc if self.filter.is_some() => self.filter = None,
            KeyCode::Esc if self.route == Route::Settings => self.navigate(Route::Today)?,
            KeyCode::Esc => self.pane = self.pane.outward(),
            _ => {}
        }
        Ok(false)
    }

    fn handle_filter_key(&mut self, key: KeyEvent) -> Result<bool> {
        match key.code {
            KeyCode::Esc => {
                self.filter = None;
                self.filter_editing = false;
            }
            KeyCode::Enter => self.filter_editing = false,
            KeyCode::Backspace => {
                if let Some(query) = &mut self.filter {
                    query.pop();
                }
            }
            KeyCode::Char(value) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                if let Some(query) = &mut self.filter {
                    query.push(value);
                }
            }
            _ => {}
        }
        Ok(false)
    }

    fn handle_modal_key(&mut self, key: KeyEvent) -> Result<bool> {
        let modal = self.modal.take().expect("checked above");
        match modal {
            Modal::QuickStart(mut form) => {
                if key.code == KeyCode::Esc {
                    return Ok(false);
                }
                if key.code == KeyCode::Enter {
                    let retained = form.clone();
                    if let Err(error) = self.submit_quick_start(form, false) {
                        self.message = Some(error.to_string());
                        self.modal = Some(Modal::QuickStart(retained));
                    }
                    return Ok(false);
                }
                if key.code == KeyCode::Char('s') && key.modifiers.contains(KeyModifiers::CONTROL) {
                    let retained = form.clone();
                    if let Err(error) = self.submit_quick_start(form, true) {
                        self.message = Some(error.to_string());
                        self.modal = Some(Modal::QuickStart(retained));
                    }
                    return Ok(false);
                }
                self.edit_quick_form(&mut form, key)?;
                self.modal = Some(Modal::QuickStart(form));
            }
            Modal::Project(mut form) => {
                if key.code == KeyCode::Esc {
                    return Ok(false);
                }
                if key.code == KeyCode::Enter
                    || (key.code == KeyCode::Char('s')
                        && key.modifiers.contains(KeyModifiers::CONTROL))
                {
                    let retained = form.clone();
                    if let Err(error) = self.submit_project(form) {
                        self.message = Some(error.to_string());
                        self.modal = Some(Modal::Project(retained));
                    }
                    return Ok(false);
                }
                edit_project_form(&mut form, key);
                self.modal = Some(Modal::Project(form));
            }
            Modal::Task(mut form) => {
                if key.code == KeyCode::Esc {
                    return Ok(false);
                }
                if key.code == KeyCode::Enter
                    || (key.code == KeyCode::Char('s')
                        && key.modifiers.contains(KeyModifiers::CONTROL))
                {
                    let retained = form.clone();
                    if let Err(error) = self.submit_task(form) {
                        self.message = Some(error.to_string());
                        self.modal = Some(Modal::Task(retained));
                    }
                    return Ok(false);
                }
                edit_task_form(&mut form, key, self.projects.len());
                self.modal = Some(Modal::Task(form));
            }
            Modal::Confirm { title, action } => match key.code {
                KeyCode::Char('y') | KeyCode::Enter => self.confirm(action)?,
                KeyCode::Char('n') | KeyCode::Esc => {}
                _ => self.modal = Some(Modal::Confirm { title, action }),
            },
            Modal::BreakOffer(kind) => match key.code {
                KeyCode::Char('y') | KeyCode::Enter => {
                    self.db.start_break(kind)?;
                    self.refresh()?;
                }
                KeyCode::Char('n') | KeyCode::Esc => {}
                _ => self.modal = Some(Modal::BreakOffer(kind)),
            },
            Modal::Recovery(entry) => match key.code {
                KeyCode::Enter | KeyCode::Char('p') => self.complete_active(true)?,
                KeyCode::Char('e') => self.complete_active(false)?,
                _ => self.modal = Some(Modal::Recovery(entry)),
            },
            Modal::JumpDate(mut input) => match key.code {
                KeyCode::Esc => {}
                KeyCode::Char(route @ ('t' | 'p' | 'c' | 's')) if input.is_empty() => {
                    self.navigate(match route {
                        't' => Route::Today,
                        'p' => Route::Projects,
                        'c' => Route::Calendar,
                        _ => Route::Settings,
                    })?;
                }
                KeyCode::Enter => match NaiveDate::parse_from_str(&input, "%Y-%m-%d") {
                    Ok(date) => {
                        self.calendar_date = date;
                        self.load_history()?;
                    }
                    Err(_) => {
                        self.message = Some("Use YYYY-MM-DD".into());
                        self.modal = Some(Modal::JumpDate(input));
                    }
                },
                KeyCode::Backspace => {
                    input.pop();
                    self.modal = Some(Modal::JumpDate(input));
                }
                KeyCode::Char(value) => {
                    input.push(value);
                    self.modal = Some(Modal::JumpDate(input));
                }
                _ => self.modal = Some(Modal::JumpDate(input)),
            },
            Modal::Palette {
                mut query,
                mut selected,
            } => match key.code {
                KeyCode::Esc | KeyCode::Char('?') => {}
                KeyCode::Backspace => {
                    query.pop();
                    selected = selected.min(palette_commands(&query).len().saturating_sub(1));
                    self.modal = Some(Modal::Palette { query, selected });
                }
                KeyCode::Up => {
                    selected = selected.saturating_sub(1);
                    self.modal = Some(Modal::Palette { query, selected });
                }
                KeyCode::Down => {
                    selected = (selected + 1).min(palette_commands(&query).len().saturating_sub(1));
                    self.modal = Some(Modal::Palette { query, selected });
                }
                KeyCode::Enter => self.execute_palette(&query, selected)?,
                KeyCode::Char(value) => {
                    query.push(value);
                    selected = 0;
                    self.modal = Some(Modal::Palette { query, selected });
                }
                _ => self.modal = Some(Modal::Palette { query, selected }),
            },
            Modal::Commands => match key.code {
                KeyCode::Esc | KeyCode::Char(' ') => {}
                KeyCode::Char('?') => self.open_palette(),
                _ => self.modal = Some(Modal::Commands),
            },
            Modal::EntryDetail(entry) => match key.code {
                KeyCode::Esc | KeyCode::Char('h') | KeyCode::Char('q') => {}
                _ => self.modal = Some(Modal::EntryDetail(entry)),
            },
            Modal::Timezone(mut input) => match key.code {
                KeyCode::Esc => {}
                KeyCode::Enter => {
                    let previous = self.settings.timezone.clone();
                    self.settings.timezone = clean_optional(input);
                    if let Err(error) = self.db.save_settings(&self.settings) {
                        self.settings.timezone = previous;
                        self.message = Some(error.to_string());
                        self.modal = Some(Modal::Timezone(
                            self.settings.timezone.clone().unwrap_or_default(),
                        ));
                    } else {
                        self.refresh()?;
                    }
                }
                KeyCode::Backspace => {
                    input.pop();
                    self.modal = Some(Modal::Timezone(input));
                }
                KeyCode::Char(value) => {
                    input.push(value);
                    self.modal = Some(Modal::Timezone(input));
                }
                _ => self.modal = Some(Modal::Timezone(input)),
            },
            Modal::Command(mut input) => match key.code {
                KeyCode::Esc => {}
                KeyCode::Enter => self.execute_command(&input)?,
                KeyCode::Backspace => {
                    input.pop();
                    self.modal = Some(Modal::Command(input));
                }
                KeyCode::Char(value) => {
                    input.push(value);
                    self.modal = Some(Modal::Command(input));
                }
                _ => self.modal = Some(Modal::Command(input)),
            },
        }
        Ok(false)
    }

    fn edit_quick_form(&mut self, form: &mut QuickStartForm, key: KeyEvent) -> Result<()> {
        match key.code {
            KeyCode::Tab | KeyCode::Down => {
                form.field = (form.field + 1) % 5;
                reset_quick_cursor(form);
            }
            KeyCode::BackTab | KeyCode::Up => {
                form.field = (form.field + 4) % 5;
                reset_quick_cursor(form);
            }
            KeyCode::Left | KeyCode::Char('h') if form.field == 0 => {
                form.project_index = form.project_index.saturating_sub(1);
                form.task_index = 0;
                self.reload_quick_tasks(form.project_index)?;
            }
            KeyCode::Right | KeyCode::Char('l') if form.field == 0 => {
                form.project_index = min(form.project_index + 1, self.projects.len());
                form.task_index = 0;
                self.reload_quick_tasks(form.project_index)?;
            }
            KeyCode::Left | KeyCode::Char('h') if form.field == 1 => {
                form.task_index = form.task_index.saturating_sub(1);
                fill_task(form, &self.quick_tasks);
            }
            KeyCode::Right | KeyCode::Char('l') if form.field == 1 => {
                form.task_index = min(form.task_index + 1, self.quick_tasks.len());
                fill_task(form, &self.quick_tasks);
            }
            _ if form.field >= 2 => {
                let mut cursor = form.cursor;
                edit_text(text_field_mut(form), &mut cursor, key);
                form.cursor = cursor;
            }
            _ => {}
        }
        Ok(())
    }

    fn submit_quick_start(&mut self, form: QuickStartForm, save_task: bool) -> Result<()> {
        let duration =
            parse_duration(&form.duration).context("invalid duration; use 25m, 1h, or seconds")?;
        let project_id = form
            .project_index
            .checked_sub(1)
            .and_then(|index| self.projects.get(index))
            .map(|p| p.id.clone());
        let mut task_id = form
            .task_index
            .checked_sub(1)
            .and_then(|index| self.quick_tasks.get(index))
            .map(|task| task.id.clone());
        if save_task {
            let title =
                clean_optional(form.title.clone()).context("a title is required to save a task")?;
            task_id = Some(self.db.create_task(&TaskDraft {
                project_id: project_id.clone(),
                title,
                description: clean_optional(form.description.clone()),
                status: TaskStatus::Todo,
                priority: None,
                estimate_pomodoros: None,
            })?);
        }
        self.db.start_focus(&NewFocus {
            project_id,
            task_id,
            title: clean_optional(form.title),
            description: clean_optional(form.description),
            override_task_text: true,
            duration_seconds: Some(duration),
        })?;
        self.navigate(Route::Today)?;
        self.pane = Pane::Right;
        Ok(())
    }

    fn submit_project(&mut self, form: ProjectForm) -> Result<()> {
        let draft = ProjectDraft {
            name: form.name,
            description: clean_optional(form.description),
            color: clean_optional(form.color),
            status: ProjectStatus::ALL[form.status_index],
        };
        if let Some(id) = form.id {
            self.db.update_project(&id, &draft)?;
        } else {
            self.db.create_project(&draft)?;
        }
        self.refresh()?;
        Ok(())
    }

    fn submit_task(&mut self, form: TaskForm) -> Result<()> {
        let project_id = form
            .project_index
            .checked_sub(1)
            .and_then(|index| self.projects.get(index))
            .map(|p| p.id.clone());
        let draft = TaskDraft {
            project_id,
            title: form.title,
            description: clean_optional(form.description),
            status: TaskStatus::ALL[form.status_index],
            priority: parse_optional_i64(&form.priority)?,
            estimate_pomodoros: parse_optional_i64(&form.estimate)?,
        };
        if let Some(id) = form.id {
            self.db.update_task(&id, &draft)?;
        } else {
            self.db.create_task(&draft)?;
        }
        self.refresh()?;
        Ok(())
    }

    fn start_contextual(&mut self) -> Result<()> {
        if self.route == Route::Projects
            && self.pane != Pane::Left
            && let Some(task) = self.selected_task().cloned()
        {
            self.db.start_focus(&NewFocus {
                task_id: Some(task.id),
                ..NewFocus::default()
            })?;
            self.navigate(Route::Today)?;
            self.pane = Pane::Right;
            return Ok(());
        }
        self.open_quick_start()
    }

    fn toggle_pause(&mut self) -> Result<()> {
        match self.active.as_ref().map(|entry| entry.status) {
            Some(TimerStatus::Running) => {
                self.db.pause()?;
            }
            Some(TimerStatus::Paused) => {
                self.db.resume()?;
            }
            _ => {}
        }
        self.refresh()?;
        Ok(())
    }

    fn complete_active(&mut self, planned: bool) -> Result<()> {
        let completed = self
            .db
            .complete_at(Utc::now().timestamp_millis(), planned)?;
        self.should_ring = self.settings.terminal_bell;
        if completed.entry_type == EntryType::Focus {
            let next = self.db.next_break_type(&self.settings)?;
            if self.settings.auto_start_break {
                self.db.start_break(next)?;
            } else {
                self.modal = Some(Modal::BreakOffer(next));
            }
        } else if self.settings.auto_start_focus {
            self.db.start_focus(&NewFocus::default())?;
        }
        self.refresh()?;
        Ok(())
    }

    pub fn tick(&mut self) -> Result<()> {
        if let Some(active) = &self.active
            && active.status == TimerStatus::Running
            && self.active_remaining() == Some(0)
            && !matches!(self.modal, Some(Modal::Recovery(_)))
        {
            self.complete_active(true)?;
        }
        Ok(())
    }

    fn archive_or_cancel(&mut self) {
        if self.active.is_some() && self.route == Route::Today {
            self.modal = Some(Modal::Confirm {
                title: "Cancel active timer? Partial time stays in history.".into(),
                action: ConfirmAction::CancelTimer,
            });
        } else if self.route == Route::Projects && self.pane == Pane::Left {
            if let Some(project) = self.selected_project() {
                self.modal = Some(Modal::Confirm {
                    title: format!("Archive project ‘{}’?", project.name),
                    action: ConfirmAction::ArchiveProject(project.id.clone()),
                });
            }
        } else if self.route == Route::Projects
            && let Some(task) = self.selected_task()
        {
            self.modal = Some(Modal::Confirm {
                title: format!("Archive task ‘{}’?", task.title),
                action: ConfirmAction::ArchiveTask(task.id.clone()),
            });
        }
    }

    fn confirm(&mut self, action: ConfirmAction) -> Result<()> {
        match action {
            ConfirmAction::CancelTimer => {
                self.db.cancel()?;
            }
            ConfirmAction::ArchiveProject(id) => self.db.archive_project(&id)?,
            ConfirmAction::ArchiveTask(id) => self.db.archive_task(&id)?,
        }
        self.refresh()?;
        Ok(())
    }

    fn open_add_form(&mut self) {
        if self.pane == Pane::Left {
            self.modal = Some(Modal::Project(ProjectForm {
                id: None,
                field: 0,
                cursor: 0,
                name: String::new(),
                description: String::new(),
                color: String::new(),
                status_index: 0,
            }));
        } else {
            self.modal = Some(Modal::Task(TaskForm {
                id: None,
                field: 0,
                cursor: 0,
                project_index: self.project_index,
                title: String::new(),
                description: String::new(),
                status_index: 1,
                priority: String::new(),
                estimate: String::new(),
            }));
        }
    }

    fn open_edit_form(&mut self) {
        if self.pane == Pane::Left {
            if let Some(project) = self.selected_project() {
                self.modal = Some(Modal::Project(ProjectForm {
                    id: Some(project.id.clone()),
                    field: 0,
                    cursor: project.name.chars().count(),
                    name: project.name.clone(),
                    description: project.description.clone().unwrap_or_default(),
                    color: project.color.clone().unwrap_or_default(),
                    status_index: ProjectStatus::ALL
                        .iter()
                        .position(|s| *s == project.status)
                        .unwrap_or(0),
                }));
            }
        } else if let Some(task) = self.selected_task() {
            let project_index = task
                .project_id
                .as_ref()
                .and_then(|id| self.projects.iter().position(|p| &p.id == id))
                .map(|i| i + 1)
                .unwrap_or(0);
            self.modal = Some(Modal::Task(TaskForm {
                id: Some(task.id.clone()),
                field: 0,
                cursor: 0,
                project_index,
                title: task.title.clone(),
                description: task.description.clone().unwrap_or_default(),
                status_index: TaskStatus::ALL
                    .iter()
                    .position(|s| *s == task.status)
                    .unwrap_or(1),
                priority: task.priority.map(|v| v.to_string()).unwrap_or_default(),
                estimate: task
                    .estimate_pomodoros
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
            }));
        }
    }

    fn open_selected(&mut self) -> Result<()> {
        match self.route {
            Route::Today => {
                if self.pane == Pane::Left {
                    self.pane = Pane::Middle;
                } else if self.pane == Pane::Middle {
                    if let Some(entry) = self.today_visible_entries().get(self.entry_index).cloned()
                    {
                        self.modal = Some(Modal::EntryDetail(entry));
                    }
                } else {
                    self.open_quick_start()?;
                }
            }
            Route::Projects => {
                if self.pane == Pane::Left {
                    self.pane = Pane::Middle;
                    self.reload_tasks()?;
                } else if self.pane == Pane::Middle {
                    self.pane = Pane::Right;
                }
            }
            Route::Calendar => match self.calendar_mode {
                CalendarMode::Day | CalendarMode::Agenda => {
                    let entries = if self.calendar_mode == CalendarMode::Day {
                        self.timeline_entries_on_selected_day()
                    } else {
                        self.agenda_entries()
                    };
                    if let Some(entry) = entries.get(self.entry_index).cloned().cloned() {
                        self.modal = Some(Modal::EntryDetail(entry));
                    }
                }
                CalendarMode::Week => {
                    let (start, _) =
                        day_bounds(self.calendar_date, self.settings.timezone.as_deref())?;
                    let hour_start = start + i64::from(self.calendar_hour) * 3_600_000;
                    let hour_end = hour_start + 3_600_000;
                    if let Some(entry) = self
                        .timeline_entries_on_selected_day()
                        .into_iter()
                        .find(|entry| {
                            let finish = entry.finished_at_ms.unwrap_or(
                                entry.started_at_ms + entry.planned_duration_seconds * 1000,
                            );
                            entry.started_at_ms < hour_end && finish > hour_start
                        })
                        .cloned()
                    {
                        self.modal = Some(Modal::EntryDetail(entry));
                    } else {
                        self.calendar_mode = CalendarMode::Day;
                        self.entry_index = 0;
                    }
                }
                CalendarMode::Month => {
                    self.calendar_mode = CalendarMode::Day;
                    self.entry_index = 0;
                }
            },
            Route::Settings => self.adjust_setting(1)?,
        }
        Ok(())
    }

    fn move_selection(&mut self, delta: isize) -> Result<()> {
        match self.route {
            Route::Today => match self.pane {
                Pane::Left => {
                    let visible = self.visible_today_scopes();
                    let position = visible
                        .iter()
                        .position(|(index, _, _)| *index == self.today_scope_index)
                        .unwrap_or(0);
                    if let Some((index, _, _)) = visible.get(shift(position, visible.len(), delta))
                    {
                        self.today_scope_index = *index;
                    }
                }
                Pane::Middle => {
                    self.entry_index =
                        shift(self.entry_index, self.today_visible_entries().len(), delta)
                }
                Pane::Right => {}
            },
            Route::Projects => match self.pane {
                Pane::Left if self.filter.is_some() => {
                    let mut visible = vec![0];
                    visible.extend(
                        self.visible_projects()
                            .into_iter()
                            .map(|(index, _)| index + 1),
                    );
                    let position = visible
                        .iter()
                        .position(|index| *index == self.project_index)
                        .unwrap_or(0);
                    self.project_index = visible[shift(position, visible.len(), delta)];
                    self.task_index = 0;
                    self.reload_tasks()?;
                }
                Pane::Left => self.select_project_delta(delta)?,
                Pane::Middle if self.filter.is_some() => {
                    let visible = self
                        .visible_tasks()
                        .into_iter()
                        .map(|(index, _)| index)
                        .collect::<Vec<_>>();
                    let position = visible
                        .iter()
                        .position(|index| *index == self.task_index)
                        .unwrap_or(0);
                    if !visible.is_empty() {
                        self.task_index = visible[shift(position, visible.len(), delta)];
                    }
                }
                Pane::Middle => self.task_index = shift(self.task_index, self.tasks.len(), delta),
                Pane::Right => {}
            },
            Route::Calendar => match self.calendar_mode {
                CalendarMode::Month => {
                    self.calendar_date += chrono::Duration::days(delta as i64 * 7);
                    self.load_history()?;
                }
                CalendarMode::Week => {
                    self.calendar_hour = shift(self.calendar_hour as usize, 24, delta) as u16
                }
                CalendarMode::Day => {
                    self.entry_index = shift(
                        self.entry_index,
                        self.timeline_entries_on_selected_day().len(),
                        delta,
                    )
                }
                CalendarMode::Agenda => {
                    self.entry_index = shift(self.entry_index, self.agenda_entries().len(), delta)
                }
            },
            Route::Settings => self.setting_index = shift(self.setting_index, 11, delta),
        }
        Ok(())
    }

    fn move_horizontal(&mut self, delta: isize) -> Result<()> {
        match self.route {
            Route::Calendar => match self.calendar_mode {
                CalendarMode::Month | CalendarMode::Week => {
                    self.calendar_date += chrono::Duration::days(delta as i64);
                    self.load_history()?;
                }
                CalendarMode::Day if delta < 0 => self.calendar_mode = CalendarMode::Month,
                CalendarMode::Day => {
                    if let Some(entry) = self
                        .timeline_entries_on_selected_day()
                        .get(self.entry_index)
                        .cloned()
                        .cloned()
                    {
                        self.modal = Some(Modal::EntryDetail(entry));
                    }
                }
                CalendarMode::Agenda => {
                    self.calendar_date += chrono::Duration::days(delta as i64);
                    self.load_history()?;
                }
            },
            Route::Settings => self.adjust_setting(delta)?,
            _ => {
                if delta < 0 {
                    self.pane = self.pane.outward();
                } else {
                    self.pane = self.pane.inward();
                }
            }
        }
        Ok(())
    }

    fn select_project_delta(&mut self, delta: isize) -> Result<()> {
        self.project_index = shift(self.project_index, self.projects.len() + 1, delta);
        self.task_index = 0;
        self.reload_tasks()
    }

    fn calendar_previous(&mut self) -> Result<()> {
        self.calendar_date = match self.calendar_mode {
            CalendarMode::Month => shift_month(self.calendar_date, -1),
            CalendarMode::Week => self.calendar_date - chrono::Duration::days(7),
            _ => self.calendar_date - chrono::Duration::days(1),
        };
        self.load_history()
    }
    fn calendar_next(&mut self) -> Result<()> {
        self.calendar_date = match self.calendar_mode {
            CalendarMode::Month => shift_month(self.calendar_date, 1),
            CalendarMode::Week => self.calendar_date + chrono::Duration::days(7),
            _ => self.calendar_date + chrono::Duration::days(1),
        };
        self.load_history()
    }

    fn adjust_setting(&mut self, delta: isize) -> Result<()> {
        let direction = if delta < 0 { -1 } else { 1 };
        match self.setting_index {
            0 => {
                self.settings.focus_seconds = (self.settings.focus_seconds + direction * 60).max(60)
            }
            1 => {
                self.settings.short_break_seconds =
                    (self.settings.short_break_seconds + direction * 60).max(60)
            }
            2 => {
                self.settings.long_break_seconds =
                    (self.settings.long_break_seconds + direction * 60).max(60)
            }
            3 => {
                self.settings.long_break_every = (self.settings.long_break_every + direction).max(1)
            }
            4 => self.settings.auto_start_break = !self.settings.auto_start_break,
            5 => self.settings.auto_start_focus = !self.settings.auto_start_focus,
            6 => {
                self.settings.week_starts_on = if self.settings.week_starts_on == 1 {
                    0
                } else {
                    1
                }
            }
            7 => {
                self.modal = Some(Modal::Timezone(
                    self.settings.timezone.clone().unwrap_or_default(),
                ));
                return Ok(());
            }
            8 => self.settings.terminal_bell = !self.settings.terminal_bell,
            9 => {
                self.settings.left_pane_percent = (i32::from(self.settings.left_pane_percent)
                    + direction as i32)
                    .clamp(10, 45) as u16
            }
            10 => {
                self.settings.middle_pane_percent = (i32::from(self.settings.middle_pane_percent)
                    + direction as i32)
                    .clamp(15, 70) as u16
            }
            _ => {}
        }
        if u32::from(self.settings.left_pane_percent) + u32::from(self.settings.middle_pane_percent)
            > 85
        {
            self.settings.middle_pane_percent = 40;
        }
        self.db.save_settings(&self.settings)?;
        Ok(())
    }

    fn navigate(&mut self, route: Route) -> Result<()> {
        self.route = route;
        self.pane = Pane::Left;
        self.filter = None;
        self.filter_editing = false;
        self.pending_g = false;
        if route == Route::Today {
            self.calendar_date = today(&self.settings);
        }
        self.refresh()?;
        if route == Route::Today && self.active.is_some() {
            self.pane = Pane::Right;
        }
        Ok(())
    }

    fn open_palette(&mut self) {
        self.modal = Some(Modal::Palette {
            query: String::new(),
            selected: 0,
        });
    }
    fn execute_palette(&mut self, query: &str, selected: usize) -> Result<()> {
        let commands = palette_commands(query);
        let Some(command) = commands
            .get(selected.min(commands.len().saturating_sub(1)))
            .copied()
        else {
            return Ok(());
        };
        self.execute_command_action(command.action)?;
        Ok(())
    }

    fn execute_command_action(&mut self, action: CommandAction) -> Result<()> {
        match action {
            CommandAction::Start => self.start_contextual()?,
            CommandAction::Navigate(route) => self.navigate(route)?,
            CommandAction::ToggleTimer => self.toggle_pause()?,
            CommandAction::CompleteTimer => {
                if self.active.is_some() {
                    self.complete_active(false)?;
                }
            }
            CommandAction::CancelOrArchive => self.archive_or_cancel(),
            CommandAction::Add if self.route == Route::Projects => self.open_add_form(),
            CommandAction::Edit if self.route == Route::Projects => self.open_edit_form(),
            CommandAction::Filter if matches!(self.route, Route::Projects | Route::Today) => {
                self.filter = Some(String::new());
                self.filter_editing = true;
            }
            CommandAction::CalendarMode(mode) => {
                self.navigate(Route::Calendar)?;
                self.calendar_mode = mode;
            }
            CommandAction::CalendarPrevious => self.calendar_previous()?,
            CommandAction::CalendarNext => self.calendar_next()?,
            CommandAction::CalendarToday => {
                self.navigate(Route::Calendar)?;
                self.calendar_date = today(&self.settings);
                self.load_history()?;
            }
            CommandAction::JumpDate => {
                self.navigate(Route::Calendar)?;
                self.modal = Some(Modal::JumpDate(String::new()));
            }
            _ => self.message = Some("That command is not available in this view".into()),
        }
        Ok(())
    }

    pub fn handle_mouse(&mut self, event: MouseEvent) -> Result<()> {
        let modal_open = self.modal.is_some();
        match event.kind {
            MouseEventKind::Drag(MouseButton::Left) => {
                self.drag_divider(event.column)?;
                return Ok(());
            }
            MouseEventKind::Up(MouseButton::Left) => {
                self.dragging = None;
                return Ok(());
            }
            MouseEventKind::ScrollUp => {
                if modal_open {
                    return Ok(());
                }
                self.focus_at(event.column, event.row);
                self.move_selection(-1)?;
                return Ok(());
            }
            MouseEventKind::ScrollDown => {
                if modal_open {
                    return Ok(());
                }
                self.focus_at(event.column, event.row);
                self.move_selection(1)?;
                return Ok(());
            }
            MouseEventKind::Down(MouseButton::Left) => {}
            _ => return Ok(()),
        }
        if let Some(action) = self
            .hit_regions
            .iter()
            .rev()
            .find(|region| region.contains(event.column, event.row))
            .map(|r| r.action.clone())
        {
            if modal_open
                && !matches!(
                    action,
                    HitAction::FormField(_)
                        | HitAction::SubmitModal
                        | HitAction::AlternateModal
                        | HitAction::CloseModal
                )
            {
                return Ok(());
            }
            match action {
                HitAction::Navigate(route) => self.navigate(route)?,
                HitAction::Focus(pane) => self.pane = pane,
                HitAction::SelectProject(index) => {
                    self.pane = Pane::Left;
                    self.project_index = index;
                    self.task_index = 0;
                    self.reload_tasks()?;
                }
                HitAction::SelectTodayScope(index) => {
                    self.pane = Pane::Left;
                    self.today_scope_index = index;
                    self.entry_index = 0;
                }
                HitAction::SelectTask(index) => {
                    self.task_index = index;
                    self.pane = Pane::Middle;
                }
                HitAction::OpenEntry(id) => {
                    if let Some(entry) = self.db.entry(&id)? {
                        self.modal = Some(Modal::EntryDetail(entry));
                    }
                }
                HitAction::OpenDate(date) => {
                    self.calendar_date = date;
                    self.calendar_mode = CalendarMode::Day;
                    self.load_history()?;
                }
                HitAction::CalendarPrevious => {
                    self.execute_command_action(CommandAction::CalendarPrevious)?
                }
                HitAction::CalendarNext => {
                    self.execute_command_action(CommandAction::CalendarNext)?
                }
                HitAction::CalendarMode(mode) => {
                    self.execute_command_action(CommandAction::CalendarMode(mode))?
                }
                HitAction::SelectSetting(index) => {
                    if self.setting_index == index {
                        self.adjust_setting(1)?;
                    } else {
                        self.setting_index = index;
                    }
                }
                HitAction::FormField(field) => self.click_modal_field(field)?,
                HitAction::Divider(divider) => self.dragging = Some(divider),
                HitAction::Commands => self.open_palette(),
                HitAction::Start => self.execute_command_action(CommandAction::Start)?,
                HitAction::Add => {
                    self.pane = Pane::Left;
                    self.execute_command_action(CommandAction::Add)?;
                }
                HitAction::AddTask => {
                    self.pane = Pane::Middle;
                    self.execute_command_action(CommandAction::Add)?;
                }
                HitAction::Edit => {
                    self.pane = Pane::Right;
                    self.execute_command_action(CommandAction::Edit)?;
                }
                HitAction::Archive => {
                    self.pane = Pane::Right;
                    self.execute_command_action(CommandAction::CancelOrArchive)?;
                }
                HitAction::ToggleTimer => {
                    self.execute_command_action(CommandAction::ToggleTimer)?
                }
                HitAction::CompleteTimer => {
                    self.execute_command_action(CommandAction::CompleteTimer)?
                }
                HitAction::CancelTimer => {
                    self.execute_command_action(CommandAction::CancelOrArchive)?
                }
                HitAction::SubmitModal => {
                    self.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))?;
                }
                HitAction::AlternateModal => {
                    self.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE))?;
                }
                HitAction::CloseModal => {
                    self.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE))?;
                }
            }
        }
        Ok(())
    }

    fn focus_at(&mut self, x: u16, y: u16) {
        if let Some(action) = self
            .hit_regions
            .iter()
            .rev()
            .find(|region| region.contains(x, y))
            .map(|r| r.action.clone())
        {
            self.pane = match action {
                HitAction::Focus(pane) => pane,
                HitAction::SelectProject(_) => Pane::Left,
                HitAction::SelectTodayScope(_) => Pane::Left,
                HitAction::SelectTask(_) | HitAction::OpenEntry(_) => Pane::Middle,
                _ => self.pane,
            };
        }
    }

    fn execute_command(&mut self, input: &str) -> Result<()> {
        let parts = input.split_whitespace().collect::<Vec<_>>();
        match parts.as_slice() {
            ["start"] => self.open_quick_start()?,
            ["settings"] | ["config"] => self.navigate(Route::Settings)?,
            ["go", "today"] => self.navigate(Route::Today)?,
            ["go", "projects"] => self.navigate(Route::Projects)?,
            ["go", "calendar"] => self.navigate(Route::Calendar)?,
            ["go", "settings"] => self.navigate(Route::Settings)?,
            ["edit"] if self.route == Route::Projects => self.open_edit_form(),
            _ => {
                self.message =
                    Some("Commands: start, edit, go today|projects|calendar|settings".into())
            }
        }
        Ok(())
    }

    fn click_modal_field(&mut self, field: usize) -> Result<()> {
        let Some(modal) = self.modal.take() else {
            return Ok(());
        };
        self.modal = Some(match modal {
            Modal::QuickStart(mut form) => {
                if form.field == field && field == 0 {
                    form.project_index = (form.project_index + 1) % (self.projects.len() + 1);
                    form.task_index = 0;
                    self.reload_quick_tasks(form.project_index)?;
                } else if form.field == field && field == 1 {
                    form.task_index = (form.task_index + 1) % (self.quick_tasks.len() + 1);
                    fill_task(&mut form, &self.quick_tasks);
                }
                form.field = field;
                reset_quick_cursor(&mut form);
                Modal::QuickStart(form)
            }
            Modal::Project(mut form) => {
                if form.field == field && field == 3 {
                    form.status_index = (form.status_index + 1) % ProjectStatus::ALL.len();
                }
                form.field = field;
                reset_project_cursor(&mut form);
                Modal::Project(form)
            }
            Modal::Task(mut form) => {
                if form.field == field && field == 0 {
                    form.project_index = (form.project_index + 1) % (self.projects.len() + 1);
                } else if form.field == field && field == 3 {
                    form.status_index = (form.status_index + 1) % TaskStatus::ALL.len();
                }
                form.field = field;
                reset_task_cursor(&mut form);
                Modal::Task(form)
            }
            other => other,
        });
        Ok(())
    }

    fn drag_divider(&mut self, column: u16) -> Result<()> {
        let Some(divider) = self.dragging else {
            return Ok(());
        };
        if self.content_rect.width == 0 {
            return Ok(());
        }
        let relative = column.saturating_sub(self.content_rect.x) as u32 * 100
            / u32::from(self.content_rect.width);
        match divider {
            Divider::Left => {
                self.settings.left_pane_percent =
                    relative.clamp(10, 85 - u32::from(self.settings.middle_pane_percent)) as u16
            }
            Divider::Middle => {
                self.settings.middle_pane_percent = relative
                    .saturating_sub(u32::from(self.settings.left_pane_percent))
                    .clamp(15, 85 - u32::from(self.settings.left_pane_percent))
                    as u16
            }
        }
        self.db.save_settings(&self.settings)?;
        Ok(())
    }
}

pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        label: "Start focus",
        key: "s",
        group: "Timer",
        context: CommandContext::Global,
        action: CommandAction::Start,
    },
    CommandSpec {
        label: "Pause or resume timer",
        key: "Space",
        group: "Timer",
        context: CommandContext::ActiveTimer,
        action: CommandAction::ToggleTimer,
    },
    CommandSpec {
        label: "Complete timer",
        key: "c",
        group: "Timer",
        context: CommandContext::ActiveTimer,
        action: CommandAction::CompleteTimer,
    },
    CommandSpec {
        label: "Cancel timer or archive work",
        key: "x",
        group: "Timer",
        context: CommandContext::WorkOrTimer,
        action: CommandAction::CancelOrArchive,
    },
    CommandSpec {
        label: "Go to Today",
        key: "g t",
        group: "Destination",
        context: CommandContext::Global,
        action: CommandAction::Navigate(Route::Today),
    },
    CommandSpec {
        label: "Go to Projects",
        key: "g p",
        group: "Destination",
        context: CommandContext::Global,
        action: CommandAction::Navigate(Route::Projects),
    },
    CommandSpec {
        label: "Go to Calendar",
        key: "g c",
        group: "Destination",
        context: CommandContext::Global,
        action: CommandAction::Navigate(Route::Calendar),
    },
    CommandSpec {
        label: "Go to Settings",
        key: "g s",
        group: "Destination",
        context: CommandContext::Global,
        action: CommandAction::Navigate(Route::Settings),
    },
    CommandSpec {
        label: "Add project or task",
        key: "a",
        group: "Work",
        context: CommandContext::Projects,
        action: CommandAction::Add,
    },
    CommandSpec {
        label: "Edit selected work",
        key: "e",
        group: "Work",
        context: CommandContext::Projects,
        action: CommandAction::Edit,
    },
    CommandSpec {
        label: "Filter current list",
        key: "/",
        group: "Work",
        context: CommandContext::Lists,
        action: CommandAction::Filter,
    },
    CommandSpec {
        label: "Month view",
        key: "m",
        group: "View",
        context: CommandContext::Calendar,
        action: CommandAction::CalendarMode(CalendarMode::Month),
    },
    CommandSpec {
        label: "Week view",
        key: "w",
        group: "View",
        context: CommandContext::Calendar,
        action: CommandAction::CalendarMode(CalendarMode::Week),
    },
    CommandSpec {
        label: "Day view",
        key: "d",
        group: "View",
        context: CommandContext::Calendar,
        action: CommandAction::CalendarMode(CalendarMode::Day),
    },
    CommandSpec {
        label: "Agenda view",
        key: "a",
        group: "View",
        context: CommandContext::Calendar,
        action: CommandAction::CalendarMode(CalendarMode::Agenda),
    },
    CommandSpec {
        label: "Previous calendar period",
        key: "[",
        group: "View",
        context: CommandContext::Calendar,
        action: CommandAction::CalendarPrevious,
    },
    CommandSpec {
        label: "Next calendar period",
        key: "]",
        group: "View",
        context: CommandContext::Calendar,
        action: CommandAction::CalendarNext,
    },
    CommandSpec {
        label: "Calendar today",
        key: "t",
        group: "View",
        context: CommandContext::Calendar,
        action: CommandAction::CalendarToday,
    },
    CommandSpec {
        label: "Jump to date",
        key: "g",
        group: "View",
        context: CommandContext::Calendar,
        action: CommandAction::JumpDate,
    },
];

pub fn palette_commands(query: &str) -> Vec<CommandSpec> {
    COMMANDS
        .iter()
        .copied()
        .filter(|command| {
            let query = query.to_lowercase();
            command.label.to_lowercase().contains(&query)
                || command.key.to_lowercase().contains(&query)
                || command.group.to_lowercase().contains(&query)
        })
        .collect()
}

fn fill_task(form: &mut QuickStartForm, tasks: &[Task]) {
    if let Some(task) = form.task_index.checked_sub(1).and_then(|i| tasks.get(i)) {
        form.title = task.title.clone();
        form.description = task.description.clone().unwrap_or_default();
    }
}
fn text_field_mut(form: &mut QuickStartForm) -> &mut String {
    match form.field {
        2 => &mut form.title,
        3 => &mut form.description,
        _ => &mut form.duration,
    }
}
fn reset_quick_cursor(form: &mut QuickStartForm) {
    form.cursor = if form.field >= 2 {
        text_field_mut(form).chars().count()
    } else {
        0
    };
}
fn edit_project_form(form: &mut ProjectForm, key: KeyEvent) {
    match key.code {
        KeyCode::Tab | KeyCode::Down => {
            form.field = (form.field + 1) % 4;
            reset_project_cursor(form);
        }
        KeyCode::BackTab | KeyCode::Up => {
            form.field = (form.field + 3) % 4;
            reset_project_cursor(form);
        }
        KeyCode::Left | KeyCode::Char('h') if form.field == 3 => {
            form.status_index = form.status_index.saturating_sub(1)
        }
        KeyCode::Right | KeyCode::Char('l') if form.field == 3 => {
            form.status_index = min(form.status_index + 1, ProjectStatus::ALL.len() - 1)
        }
        _ if form.field < 3 => {
            let mut cursor = form.cursor;
            edit_text(project_text(form), &mut cursor, key);
            form.cursor = cursor;
        }
        _ => {}
    }
}
fn project_text(form: &mut ProjectForm) -> &mut String {
    match form.field {
        0 => &mut form.name,
        1 => &mut form.description,
        _ => &mut form.color,
    }
}
fn reset_project_cursor(form: &mut ProjectForm) {
    form.cursor = if form.field < 3 {
        project_text(form).chars().count()
    } else {
        0
    };
}
fn edit_task_form(form: &mut TaskForm, key: KeyEvent, projects: usize) {
    match key.code {
        KeyCode::Tab | KeyCode::Down => {
            form.field = (form.field + 1) % 6;
            reset_task_cursor(form);
        }
        KeyCode::BackTab | KeyCode::Up => {
            form.field = (form.field + 5) % 6;
            reset_task_cursor(form);
        }
        KeyCode::Left | KeyCode::Char('h') if form.field == 0 => {
            form.project_index = form.project_index.saturating_sub(1)
        }
        KeyCode::Right | KeyCode::Char('l') if form.field == 0 => {
            form.project_index = min(form.project_index + 1, projects)
        }
        KeyCode::Left | KeyCode::Char('h') if form.field == 3 => {
            form.status_index = form.status_index.saturating_sub(1)
        }
        KeyCode::Right | KeyCode::Char('l') if form.field == 3 => {
            form.status_index = min(form.status_index + 1, TaskStatus::ALL.len() - 1)
        }
        _ if !matches!(form.field, 0 | 3) => {
            let mut cursor = form.cursor;
            edit_text(task_text(form), &mut cursor, key);
            form.cursor = cursor;
        }
        _ => {}
    }
}
fn reset_task_cursor(form: &mut TaskForm) {
    form.cursor = if matches!(form.field, 0 | 3) {
        0
    } else {
        task_text(form).chars().count()
    };
}
fn task_text(form: &mut TaskForm) -> &mut String {
    match form.field {
        1 => &mut form.title,
        2 => &mut form.description,
        4 => &mut form.priority,
        _ => &mut form.estimate,
    }
}
fn edit_text(value: &mut String, cursor: &mut usize, key: KeyEvent) {
    let len = value.chars().count();
    *cursor = (*cursor).min(len);
    match key.code {
        KeyCode::Left => *cursor = cursor.saturating_sub(1),
        KeyCode::Right => *cursor = (*cursor + 1).min(len),
        KeyCode::Home => *cursor = 0,
        KeyCode::End => *cursor = len,
        KeyCode::Backspace if *cursor > 0 => {
            let start = char_byte_index(value, *cursor - 1);
            let end = char_byte_index(value, *cursor);
            value.replace_range(start..end, "");
            *cursor -= 1;
        }
        KeyCode::Delete if *cursor < len => {
            let start = char_byte_index(value, *cursor);
            let end = char_byte_index(value, *cursor + 1);
            value.replace_range(start..end, "");
        }
        KeyCode::Char(character) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
            let index = char_byte_index(value, *cursor);
            value.insert(index, character);
            *cursor += 1;
        }
        _ => {}
    }
}
fn char_byte_index(value: &str, character_index: usize) -> usize {
    value
        .char_indices()
        .nth(character_index)
        .map(|(index, _)| index)
        .unwrap_or(value.len())
}
fn parse_optional_i64(value: &str) -> Result<Option<i64>> {
    if value.trim().is_empty() {
        Ok(None)
    } else {
        Ok(Some(value.trim().parse()?))
    }
}
pub fn parse_duration(value: &str) -> Result<i64> {
    const MAX_DURATION_SECONDS: i64 = 365 * 24 * 60 * 60;
    let value = value.trim().to_lowercase();
    let (number, multiplier) = if let Some(number) = value.strip_suffix('m') {
        (number.trim(), 60)
    } else if let Some(number) = value.strip_suffix('h') {
        (number.trim(), 3600)
    } else {
        (value.as_str(), 1)
    };
    let seconds = number
        .parse::<i64>()?
        .checked_mul(multiplier)
        .context("duration is too large")?;
    if seconds <= 0 {
        bail!("duration must be positive")
    }
    if seconds > MAX_DURATION_SECONDS {
        bail!("duration must be no more than 365 days")
    }
    Ok(seconds)
}
fn shift(current: usize, len: usize, delta: isize) -> usize {
    if len == 0 {
        return 0;
    }
    if delta < 0 {
        current.saturating_sub(delta.unsigned_abs())
    } else {
        min(current.saturating_add(delta as usize), len - 1)
    }
}
fn shift_month(date: NaiveDate, delta: i32) -> NaiveDate {
    use chrono::Datelike;
    let month0 = date.year() * 12 + date.month0() as i32 + delta;
    let year = month0.div_euclid(12);
    let month = month0.rem_euclid(12) as u32 + 1;
    let mut day = date.day();
    loop {
        if let Some(value) = NaiveDate::from_ymd_opt(year, month, day) {
            return value;
        }
        day -= 1;
    }
}
pub fn today(settings: &Settings) -> NaiveDate {
    let now = Utc::now();
    if let Some(zone) = settings
        .timezone
        .as_deref()
        .and_then(|z| z.parse::<chrono_tz::Tz>().ok())
    {
        now.with_timezone(&zone).date_naive()
    } else {
        now.with_timezone(&Local).date_naive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyEvent, KeyModifiers};
    use uuid::Uuid;

    fn app() -> App {
        let path = std::env::temp_dir().join(format!("pomo-app-{}.db", Uuid::new_v4()));
        App::new(Database::open(path).unwrap()).unwrap()
    }

    fn press(app: &mut App, code: KeyCode) {
        app.handle_key(KeyEvent::new(code, KeyModifiers::NONE))
            .unwrap();
    }

    fn text(app: &mut App, value: &str) {
        for character in value.chars() {
            press(app, KeyCode::Char(character));
        }
    }
    #[test]
    fn parses_durations() {
        assert_eq!(parse_duration("25m").unwrap(), 1500);
        assert_eq!(parse_duration("1h").unwrap(), 3600);
        assert_eq!(parse_duration("90").unwrap(), 90);
        assert!(parse_duration("0").is_err());
        assert!(parse_duration("0m").is_err());
        assert!(parse_duration("-1h").is_err());
        assert!(parse_duration("153722867280912931m").is_err());
        assert!(parse_duration("8761h").is_err());
    }
    #[test]
    fn hit_region_edges() {
        let hit = HitRegion {
            rect: Rect::new(2, 3, 4, 2),
            action: HitAction::Commands,
        };
        assert!(hit.contains(2, 3));
        assert!(hit.contains(5, 4));
        assert!(!hit.contains(6, 4));
    }

    #[test]
    fn launches_on_home_today_and_navigates_every_route() {
        let mut app = app();
        assert_eq!(app.route, Route::Today);
        for (key, route) in [
            ('p', Route::Projects),
            ('c', Route::Calendar),
            ('s', Route::Settings),
            ('t', Route::Today),
        ] {
            if app.route == Route::Calendar && key != 't' {
                app.modal = None;
                app.navigate(route).unwrap();
            } else {
                press(&mut app, KeyCode::Char('g'));
                press(&mut app, KeyCode::Char(key));
            }
            assert_eq!(app.route, route);
        }
    }

    #[test]
    fn quick_start_pause_resume_and_confirm_cancel() {
        let mut app = app();
        press(&mut app, KeyCode::Char('s'));
        assert!(matches!(app.modal, Some(Modal::QuickStart(_))));
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.active.as_ref().unwrap().entry_type, EntryType::Focus);
        assert_eq!(app.pane, Pane::Right);
        press(&mut app, KeyCode::Char(' '));
        assert_eq!(app.active.as_ref().unwrap().status, TimerStatus::Paused);
        press(&mut app, KeyCode::Char(' '));
        assert_eq!(app.active.as_ref().unwrap().status, TimerStatus::Running);
        press(&mut app, KeyCode::Char('x'));
        assert!(matches!(app.modal, Some(Modal::Confirm { .. })));
        press(&mut app, KeyCode::Char('n'));
        assert!(app.active.is_some());
        press(&mut app, KeyCode::Char('x'));
        press(&mut app, KeyCode::Char('y'));
        assert!(app.active.is_none());
    }

    #[test]
    fn quick_start_accepts_title_and_can_promote_it_to_a_task() {
        let mut app = app();
        press(&mut app, KeyCode::Char('s'));
        press(&mut app, KeyCode::Tab);
        press(&mut app, KeyCode::Tab);
        text(&mut app, "Write design");
        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
            .unwrap();
        let timer = app.active.as_ref().unwrap();
        assert_eq!(timer.title.as_deref(), Some("Write design"));
        assert!(timer.task_id.is_some());
        assert_eq!(app.db.tasks(None, false).unwrap().len(), 1);
    }

    #[test]
    fn invalid_quick_start_duration_keeps_the_form_open() {
        let mut app = app();
        press(&mut app, KeyCode::Char('s'));
        for _ in 0..4 {
            press(&mut app, KeyCode::Tab);
        }
        for _ in 0..3 {
            press(&mut app, KeyCode::Backspace);
        }
        text(&mut app, "0");
        press(&mut app, KeyCode::Enter);
        assert!(matches!(app.modal, Some(Modal::QuickStart(_))));
        assert!(app.message.is_some());
        assert!(app.active.is_none());
    }

    #[test]
    fn project_and_task_forms_create_start_and_archive_work() {
        let mut app = app();
        press(&mut app, KeyCode::Char('g'));
        press(&mut app, KeyCode::Char('p'));
        press(&mut app, KeyCode::Char('a'));
        text(&mut app, "Pomo");
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.projects.len(), 1);
        app.project_index = 1;
        app.reload_tasks().unwrap();
        app.pane = Pane::Middle;
        press(&mut app, KeyCode::Char('a'));
        press(&mut app, KeyCode::Tab);
        text(&mut app, "Build UI");
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.tasks.len(), 1);
        press(&mut app, KeyCode::Char('s'));
        assert_eq!(
            app.active.as_ref().unwrap().title.as_deref(),
            Some("Build UI")
        );
        app.db.cancel().unwrap();
        app.refresh().unwrap();
        app.navigate(Route::Projects).unwrap();
        app.project_index = 1;
        app.reload_tasks().unwrap();
        app.pane = Pane::Middle;
        press(&mut app, KeyCode::Char('x'));
        press(&mut app, KeyCode::Char('y'));
        assert!(app.tasks[0].archived_at_ms.is_some());
    }

    #[test]
    fn settings_changes_persist_and_escape_returns_today() {
        let mut app = app();
        press(&mut app, KeyCode::Char('g'));
        press(&mut app, KeyCode::Char('s'));
        assert_eq!(app.route, Route::Settings);
        let original = app.settings.focus_seconds;
        press(&mut app, KeyCode::Char('l'));
        assert_eq!(app.db.settings().unwrap().focus_seconds, original + 60);
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.route, Route::Today);
    }

    #[test]
    fn calendar_modes_jump_prompt_filter_and_internal_command_work() {
        let mut app = app();
        press(&mut app, KeyCode::Char('g'));
        press(&mut app, KeyCode::Char('c'));
        for (key, mode) in [
            ('w', CalendarMode::Week),
            ('d', CalendarMode::Day),
            ('a', CalendarMode::Agenda),
            ('m', CalendarMode::Month),
        ] {
            press(&mut app, KeyCode::Char(key));
            assert_eq!(app.calendar_mode, mode);
        }
        press(&mut app, KeyCode::Char('g'));
        assert!(matches!(app.modal, Some(Modal::JumpDate(_))));
        press(&mut app, KeyCode::Esc);
        app.navigate(Route::Projects).unwrap();
        press(&mut app, KeyCode::Char('/'));
        text(&mut app, "pom");
        assert_eq!(app.filter.as_deref(), Some("pom"));
        press(&mut app, KeyCode::Esc);
        assert!(app.filter.is_none());
        press(&mut app, KeyCode::Char(':'));
        text(&mut app, "settings");
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.route, Route::Settings);
    }

    #[test]
    fn command_menu_and_palette_share_the_full_registry() {
        let mut app = app();
        assert!(COMMANDS.len() >= 19);
        press(&mut app, KeyCode::Char(' '));
        assert!(matches!(app.modal, Some(Modal::Commands)));
        press(&mut app, KeyCode::Char('?'));
        assert!(matches!(app.modal, Some(Modal::Palette { .. })));
        assert_eq!(palette_commands("").len(), COMMANDS.len());
        app.execute_palette("go to settings", 0).unwrap();
        assert_eq!(app.route, Route::Settings);
    }

    #[test]
    fn text_forms_support_cursor_insertion_home_delete_and_unicode() {
        let mut app = app();
        press(&mut app, KeyCode::Char('s'));
        press(&mut app, KeyCode::Tab);
        press(&mut app, KeyCode::Tab);
        text(&mut app, "abç");
        press(&mut app, KeyCode::Left);
        press(&mut app, KeyCode::Char('X'));
        press(&mut app, KeyCode::Home);
        press(&mut app, KeyCode::Delete);
        press(&mut app, KeyCode::End);
        press(&mut app, KeyCode::Backspace);
        assert!(matches!(
            app.modal,
            Some(Modal::QuickStart(QuickStartForm { ref title, cursor: 2, .. }))
                if title == "bX"
        ));
    }

    #[test]
    fn horizontal_pane_navigation_stops_at_outer_edges() {
        let mut app = app();
        app.pane = Pane::Left;
        press(&mut app, KeyCode::Char('h'));
        assert_eq!(app.pane, Pane::Left);
        app.pane = Pane::Right;
        press(&mut app, KeyCode::Char('l'));
        assert_eq!(app.pane, Pane::Right);
    }

    #[test]
    fn filters_apply_only_to_the_focused_list_pane() {
        let mut app = app();
        for name in ["Alpha", "Build"] {
            app.db
                .create_project(&ProjectDraft {
                    name: name.into(),
                    description: None,
                    color: None,
                    status: ProjectStatus::Active,
                })
                .unwrap();
        }
        app.refresh().unwrap();
        app.filter = Some("build".into());
        app.pane = Pane::Middle;
        assert_eq!(app.visible_projects().len(), 2);
        app.pane = Pane::Left;
        assert_eq!(app.visible_projects().len(), 1);
        app.pane = Pane::Right;
        assert!(
            !COMMANDS
                .iter()
                .find(|command| command.key == "/")
                .unwrap()
                .available(&app)
        );
    }

    #[test]
    fn project_archive_does_not_cancel_an_active_timer() {
        let mut app = app();
        app.db
            .create_project(&ProjectDraft {
                name: "Keep timer".into(),
                description: None,
                color: None,
                status: ProjectStatus::Active,
            })
            .unwrap();
        app.db.start_focus(&NewFocus::default()).unwrap();
        app.refresh().unwrap();
        app.navigate(Route::Projects).unwrap();
        app.project_index = 1;
        app.pane = Pane::Left;
        press(&mut app, KeyCode::Char('x'));
        assert!(matches!(
            app.modal,
            Some(Modal::Confirm {
                action: ConfirmAction::ArchiveProject(_),
                ..
            })
        ));
        assert!(app.active.is_some());
    }

    #[test]
    fn day_overlap_and_agenda_keyboard_open_the_rendered_entries() {
        let mut app = app();
        app.settings.timezone = Some("UTC".into());
        app.db.save_settings(&app.settings).unwrap();
        let date = NaiveDate::from_ymd_opt(2026, 8, 16).unwrap();
        let (day_start, _) = day_bounds(date, Some("UTC")).unwrap();
        let timer = app
            .db
            .start_focus_at(
                &NewFocus {
                    title: Some("Cross midnight".into()),
                    duration_seconds: Some(7200),
                    ..NewFocus::default()
                },
                day_start - 1_800_000,
            )
            .unwrap();
        app.db.complete_at(day_start + 1_800_000, false).unwrap();
        app.route = Route::Calendar;
        app.calendar_date = date;
        app.calendar_mode = CalendarMode::Day;
        app.load_history().unwrap();
        assert!(app.entries_on_selected_day().is_empty());
        assert_eq!(app.timeline_entries_on_selected_day().len(), 1);
        app.open_selected().unwrap();
        assert!(matches!(app.modal, Some(Modal::EntryDetail(ref entry)) if entry.id == timer.id));
        app.modal = None;
        app.calendar_mode = CalendarMode::Agenda;
        app.calendar_date = date - chrono::Duration::days(1);
        app.load_history().unwrap();
        assert_eq!(app.agenda_entries().len(), 1);
        app.open_selected().unwrap();
        assert!(matches!(app.modal, Some(Modal::EntryDetail(_))));
    }

    #[test]
    fn completion_offers_break_and_recovery_uses_planned_end() {
        let path = std::env::temp_dir().join(format!("pomo-recovery-{}.db", Uuid::new_v4()));
        let mut db = Database::open(&path).unwrap();
        let now = Utc::now().timestamp_millis();
        let timer = db
            .start_focus_at(
                &NewFocus {
                    duration_seconds: Some(60),
                    ..NewFocus::default()
                },
                now - 120_000,
            )
            .unwrap();
        let mut app = App::new(db).unwrap();
        assert_eq!(app.pane, Pane::Right);
        assert!(matches!(app.modal, Some(Modal::Recovery(_))));
        press(&mut app, KeyCode::Enter);
        assert!(matches!(
            app.modal,
            Some(Modal::BreakOffer(EntryType::ShortBreak))
        ));
        let recorded = app.db.entry(&timer.id).unwrap().unwrap();
        assert_eq!(recorded.elapsed_seconds, Some(60));
        press(&mut app, KeyCode::Char('y'));
        assert_eq!(
            app.active.as_ref().unwrap().entry_type,
            EntryType::ShortBreak
        );
    }

    #[test]
    fn automatic_long_break_and_following_focus_respect_settings() {
        let mut app = app();
        app.settings.long_break_every = 1;
        app.settings.auto_start_break = true;
        app.settings.auto_start_focus = true;
        app.db.save_settings(&app.settings).unwrap();
        app.db.start_focus(&NewFocus::default()).unwrap();
        app.refresh().unwrap();
        app.complete_active(false).unwrap();
        assert_eq!(
            app.active.as_ref().unwrap().entry_type,
            EntryType::LongBreak
        );
        app.complete_active(false).unwrap();
        assert_eq!(app.active.as_ref().unwrap().entry_type, EntryType::Focus);
    }
}
