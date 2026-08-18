use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, Local, NaiveDate, Utc};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
};

use crate::{
    app::{
        App, COMMANDS, CalendarMode, Divider, HitAction, HitRegion, Modal, Pane, Route,
        palette_commands,
    },
    db::day_bounds,
    model::{EntryType, TimerEntry, TimerStatus, format_clock, format_duration},
};

const ACCENT: Color = Color::Rgb(120, 190, 255);
const MUTED: Color = Color::Rgb(115, 125, 140);
const ACTIVE_BG: Color = Color::Rgb(35, 58, 78);
const PANEL_BG: Color = Color::Rgb(15, 19, 25);

pub fn draw(frame: &mut Frame<'_>, app: &mut App) {
    app.hit_regions.clear();
    let area = frame.area();
    if area.width < 80 || area.height < 24 {
        frame.render_widget(
            Paragraph::new(format!(
                "Pomo needs at least 80×24\nCurrent terminal: {}×{}\n\nResize the terminal to continue.",
                area.width, area.height
            ))
            .alignment(Alignment::Center)
            .block(Block::bordered().title(" Pomo ")),
            area,
        );
        return;
    }

    let [header, content, footer] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Min(1),
        Constraint::Length(2),
    ])
    .areas(area);
    app.content_rect = content;
    render_header(frame, app, header);
    match app.route {
        Route::Today => render_today(frame, app, content),
        Route::Projects => render_projects(frame, app, content),
        Route::Calendar => render_calendar(frame, app, content),
        Route::Settings => render_settings(frame, app, content),
    }
    render_footer(frame, app, footer);
    if app.filter.is_some() {
        render_filter(frame, app, area);
    }
    if app.modal.is_some() {
        render_modal(frame, app, area);
    }
}

fn render_header(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let now = Utc::now().timestamp_millis();
    let date = match app.route {
        Route::Calendar => app.calendar_date.format("%a %b %-d, %Y").to_string(),
        _ => crate::app::today(&app.settings)
            .format("%a %b %-d, %Y")
            .to_string(),
    };
    let title = format!(" Pomo  ·  {}  ·  {} ", app.route.label(), date);
    let clock = format!(" {} ", format_clock(now, app.settings.timezone.as_deref()));
    let width = area.width as usize;
    let space = width.saturating_sub(title.len() + clock.len());
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                title,
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
            ),
            Span::raw(" ".repeat(space)),
            Span::styled(clock, Style::default().fg(Color::White)),
        ]))
        .style(Style::default().bg(Color::Rgb(22, 27, 35))),
        area,
    );
}

fn render_footer(frame: &mut Frame<'_>, app: &mut App, area: Rect) {
    let tabs = [
        Route::Today,
        Route::Projects,
        Route::Calendar,
        Route::Settings,
    ];
    let mut spans = vec![Span::raw(" ")];
    let mut x = area.x + 1;
    for route in tabs {
        let label = format!(" {} ", route.label());
        let width = label.chars().count() as u16;
        app.hit_regions.push(HitRegion {
            rect: Rect::new(x, area.y, width, 1),
            action: HitAction::Navigate(route),
        });
        spans.push(Span::styled(
            label,
            if route == app.route {
                Style::default()
                    .fg(Color::Black)
                    .bg(ACCENT)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::Gray)
            },
        ));
        spans.push(Span::raw(" "));
        x += width + 1;
    }
    let hint = match (app.route, app.pane, app.active.as_ref()) {
        (Route::Today, Pane::Right, Some(timer)) if timer.status == TimerStatus::Paused => {
            "Space resume  c done  x cancel"
        }
        (Route::Today, Pane::Right, Some(_)) => "Space pause  c done  x cancel",
        (Route::Today, Pane::Left, _) => "s start  / filter  l inward",
        (Route::Today, Pane::Middle, _) => "j/k select  Enter detail",
        (Route::Today, Pane::Right, None) => "s start",
        (Route::Projects, Pane::Left, _) => "a project  e edit  x archive",
        (Route::Projects, Pane::Middle, _) => "a task  s start  / filter",
        (Route::Projects, Pane::Right, _) => "e edit  x archive  h outward",
        (Route::Calendar, _, _) => "m/w/d/a view  hjkl  [ ] period",
        (Route::Settings, _, _) => "j/k select  h/l change  Esc Today",
    };
    frame.render_widget(
        Block::new().style(Style::default().bg(Color::Rgb(22, 27, 35))),
        area,
    );
    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(Style::default().bg(Color::Rgb(22, 27, 35))),
        area,
    );
    let commands_width = 12.min(area.width);
    let commands_rect = Rect::new(
        area.right().saturating_sub(commands_width),
        area.y,
        commands_width,
        1,
    );
    let hint_rect = Rect::new(x, area.y, commands_rect.x.saturating_sub(x), 1);
    frame.render_widget(
        Paragraph::new(hint)
            .alignment(Alignment::Right)
            .style(Style::default().fg(MUTED).bg(Color::Rgb(22, 27, 35))),
        hint_rect,
    );
    frame.render_widget(
        Paragraph::new(" ? Commands ")
            .alignment(Alignment::Center)
            .style(Style::default().fg(ACCENT).bg(Color::Rgb(22, 27, 35))),
        commands_rect,
    );
    app.hit_regions.push(HitRegion {
        rect: commands_rect,
        action: HitAction::Commands,
    });
    if let Some(message) = &app.message {
        let notice = Rect::new(area.x, area.y.saturating_sub(1), area.width, 1);
        frame.render_widget(
            Paragraph::new(format!(" {message}")).style(
                Style::default()
                    .fg(Color::Yellow)
                    .bg(Color::Rgb(42, 35, 15)),
            ),
            notice,
        );
    }
}

fn pane_areas(app: &mut App, area: Rect) -> [Rect; 3] {
    let right =
        100_u16.saturating_sub(app.settings.left_pane_percent + app.settings.middle_pane_percent);
    let chunks = Layout::new(
        Direction::Horizontal,
        [
            Constraint::Percentage(app.settings.left_pane_percent),
            Constraint::Percentage(app.settings.middle_pane_percent),
            Constraint::Percentage(right),
        ],
    )
    .split(area);
    let result = [chunks[0], chunks[1], chunks[2]];
    for (rect, pane) in result
        .into_iter()
        .zip([Pane::Left, Pane::Middle, Pane::Right])
    {
        app.hit_regions.push(HitRegion {
            rect,
            action: HitAction::Focus(pane),
        });
    }
    app.hit_regions.push(HitRegion {
        rect: Rect::new(result[0].right().saturating_sub(1), area.y, 2, area.height),
        action: HitAction::Divider(Divider::Left),
    });
    app.hit_regions.push(HitRegion {
        rect: Rect::new(result[1].right().saturating_sub(1), area.y, 2, area.height),
        action: HitAction::Divider(Divider::Middle),
    });
    result
}

fn panel(title: impl Into<String>, focused: bool) -> Block<'static> {
    Block::default()
        .title(format!(" {} ", title.into()))
        .borders(Borders::ALL)
        .border_style(if focused {
            Style::default().fg(ACCENT)
        } else {
            Style::default().fg(Color::DarkGray)
        })
        .style(Style::default().bg(PANEL_BG))
}

fn render_today(frame: &mut Frame<'_>, app: &mut App, area: Rect) {
    if area.width < 105 {
        match app.pane {
            Pane::Left => render_today_scopes(frame, app, area),
            Pane::Middle => {
                let entries = app.today_visible_entries();
                render_entry_list(frame, app, area, "Today timeline", &entries, false);
            }
            Pane::Right => render_timer(frame, app, area),
        }
        return;
    }
    let panes = pane_areas(app, area);
    render_today_scopes(frame, app, panes[0]);
    let entries = app.today_visible_entries();
    render_entry_list(frame, app, panes[1], "Today timeline", &entries, false);
    render_timer(frame, app, panes[2]);
}

fn render_today_scopes(frame: &mut Frame<'_>, app: &mut App, area: Rect) {
    let block = panel("Work scope", app.pane == Pane::Left);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let rows = app.visible_today_scopes();
    let selected = rows
        .iter()
        .position(|(index, _, _)| *index == app.today_scope_index)
        .unwrap_or(0);
    let start = window_start(selected, rows.len(), inner.height as usize);
    let visible = rows.iter().skip(start).take(inner.height as usize);
    let lines = visible
        .clone()
        .map(|(index, label, archived)| {
            selected_line(label, app.today_scope_index == *index, *archived)
        })
        .collect::<Vec<_>>();
    frame.render_widget(Paragraph::new(lines), inner);
    for (row, (index, _, _)) in visible.enumerate() {
        app.hit_regions.push(HitRegion {
            rect: Rect::new(inner.x, inner.y + row as u16, inner.width, 1),
            action: HitAction::SelectTodayScope(*index),
        });
    }
}

fn render_projects(frame: &mut Frame<'_>, app: &mut App, area: Rect) {
    if area.width < 105 {
        match app.pane {
            Pane::Left => render_project_list(frame, app, area, "Projects"),
            Pane::Middle => render_task_list(frame, app, area),
            Pane::Right => render_task_detail(frame, app, area),
        }
        return;
    }
    let panes = pane_areas(app, area);
    render_project_list(frame, app, panes[0], "Projects");
    render_task_list(frame, app, panes[1]);
    render_task_detail(frame, app, panes[2]);
}

fn render_project_list(frame: &mut Frame<'_>, app: &mut App, area: Rect, title: &str) {
    let block = panel(title, app.pane == Pane::Left);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let project_rows: Vec<(usize, String, bool)> = app
        .visible_projects()
        .into_iter()
        .map(|(index, project)| {
            let archived = project.archived_at_ms.is_some();
            (
                index + 1,
                format!(
                    "{}  {}",
                    project.name,
                    if archived {
                        "archived"
                    } else {
                        project.status.label()
                    }
                ),
                archived,
            )
        })
        .collect();
    let mut rows = vec![(0, "Loose work".to_owned(), false)];
    rows.extend(project_rows);
    let selected = rows
        .iter()
        .position(|(index, _, _)| *index == app.project_index)
        .unwrap_or(0);
    let height = inner.height.saturating_sub(1) as usize;
    let start = window_start(selected, rows.len(), height);
    let visible = rows.iter().skip(start).take(height);
    let mut lines = Vec::new();
    for (index, label, archived) in visible.clone() {
        lines.push(selected_line(label, app.project_index == *index, *archived));
    }
    frame.render_widget(Paragraph::new(lines), inner);
    for (row, (index, _, _)) in visible.enumerate() {
        app.hit_regions.push(HitRegion {
            rect: Rect::new(inner.x, inner.y + row as u16, inner.width, 1),
            action: HitAction::SelectProject(*index),
        });
    }
    if app.route == Route::Projects && inner.height > 2 {
        let rect = Rect::new(inner.x, inner.bottom() - 1, inner.width, 1);
        frame.render_widget(
            Paragraph::new(" + New project ")
                .alignment(Alignment::Center)
                .style(Style::default().fg(ACCENT).bg(ACTIVE_BG)),
            rect,
        );
        app.hit_regions.push(HitRegion {
            rect,
            action: HitAction::Add,
        });
    }
}

fn render_task_list(frame: &mut Frame<'_>, app: &mut App, area: Rect) {
    let project = app
        .selected_project()
        .map(|project| project.name.as_str())
        .unwrap_or("Loose tasks");
    let block = panel(format!("{project} tasks"), app.pane == Pane::Middle);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let rows: Vec<(usize, String, bool)> = app
        .visible_tasks()
        .into_iter()
        .map(|(index, task)| {
            (
                index,
                format!("{}  {}", task.title, task.status.label()),
                task.archived_at_ms.is_some(),
            )
        })
        .collect();
    if rows.is_empty() {
        frame.render_widget(
            Paragraph::new("No tasks\n\nPress a or click below to create one.")
                .style(Style::default().fg(MUTED)),
            inner,
        );
        if inner.height > 2 {
            let rect = Rect::new(inner.x, inner.bottom() - 1, inner.width, 1);
            frame.render_widget(
                Paragraph::new(" + New task ")
                    .alignment(Alignment::Center)
                    .style(Style::default().fg(ACCENT).bg(ACTIVE_BG)),
                rect,
            );
            app.hit_regions.push(HitRegion {
                rect,
                action: HitAction::AddTask,
            });
        }
        return;
    }
    let selected = rows
        .iter()
        .position(|(index, _, _)| *index == app.task_index)
        .unwrap_or(0);
    let height = inner.height.saturating_sub(1) as usize;
    let start = window_start(selected, rows.len(), height);
    let visible = rows.iter().skip(start).take(height);
    let lines = visible
        .clone()
        .map(|(index, label, archived)| selected_line(label, app.task_index == *index, *archived))
        .collect::<Vec<_>>();
    frame.render_widget(Paragraph::new(lines), inner);
    for (row, (index, _, _)) in visible.enumerate() {
        app.hit_regions.push(HitRegion {
            rect: Rect::new(inner.x, inner.y + row as u16, inner.width, 1),
            action: HitAction::SelectTask(*index),
        });
    }
    if inner.height > 2 {
        let rect = Rect::new(inner.x, inner.bottom() - 1, inner.width, 1);
        frame.render_widget(
            Paragraph::new(" + New task ")
                .alignment(Alignment::Center)
                .style(Style::default().fg(ACCENT).bg(ACTIVE_BG)),
            rect,
        );
        app.hit_regions.push(HitRegion {
            rect,
            action: HitAction::AddTask,
        });
    }
}

fn render_task_detail(frame: &mut Frame<'_>, app: &mut App, area: Rect) {
    let block = panel("Task detail", app.pane == Pane::Right);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let Some(task) = app.selected_task() else {
        frame.render_widget(
            Paragraph::new("Select a task to see details.").style(Style::default().fg(MUTED)),
            inner,
        );
        return;
    };
    let (sessions, seconds) = app.db.task_totals(&task.id).unwrap_or_default();
    let project = task
        .project_id
        .as_ref()
        .and_then(|id| app.projects.iter().find(|p| &p.id == id))
        .map(|p| p.name.as_str())
        .unwrap_or("Loose work");
    let content = vec![
        Line::styled(
            task.title.clone(),
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ),
        Line::raw(format!("{project} · {}", task.status.label())),
        Line::raw(""),
        Line::raw(
            task.description
                .clone()
                .unwrap_or_else(|| "No description".into()),
        ),
        Line::raw(""),
        Line::raw(format!(
            "Priority: {}",
            task.priority
                .map(|p| p.to_string())
                .unwrap_or_else(|| "—".into())
        )),
        Line::raw(format!(
            "Estimate: {} pomodoros",
            task.estimate_pomodoros
                .map(|p| p.to_string())
                .unwrap_or_else(|| "—".into())
        )),
        Line::raw(format!(
            "Actual: {sessions} sessions · {}",
            format_duration(seconds)
        )),
        Line::raw(""),
        Line::styled("s start  e edit  x archive", Style::default().fg(MUTED)),
    ];
    frame.render_widget(Paragraph::new(content).wrap(Wrap { trim: true }), inner);
    if inner.height > 3 {
        let buttons = Layout::horizontal([Constraint::Ratio(1, 3); 3]).split(Rect::new(
            inner.x,
            inner.bottom() - 1,
            inner.width,
            1,
        ));
        for (rect, label, action) in [
            (buttons[0], " Start ", HitAction::Start),
            (buttons[1], " Edit ", HitAction::Edit),
            (buttons[2], " Archive ", HitAction::Archive),
        ] {
            frame.render_widget(
                Paragraph::new(label)
                    .alignment(Alignment::Center)
                    .style(Style::default().fg(ACCENT).bg(ACTIVE_BG)),
                rect,
            );
            app.hit_regions.push(HitRegion { rect, action });
        }
    }
}

fn render_entry_list(
    frame: &mut Frame<'_>,
    app: &mut App,
    area: Rect,
    title: &str,
    entries: &[TimerEntry],
    calendar: bool,
) {
    let block = panel(title, !calendar && app.pane == Pane::Middle);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if entries.is_empty() {
        frame.render_widget(
            Paragraph::new("Nothing recorded yet.").style(Style::default().fg(MUTED)),
            inner,
        );
        return;
    }
    let start = window_start(app.entry_index, entries.len(), inner.height as usize);
    let visible = entries
        .iter()
        .enumerate()
        .skip(start)
        .take(inner.height as usize);
    let lines = visible
        .clone()
        .map(|(index, entry)| {
            let marker = if entry.status == TimerStatus::Completed {
                "●"
            } else if entry.status == TimerStatus::Cancelled {
                "×"
            } else {
                "◐"
            };
            let duration = entry
                .elapsed_seconds
                .unwrap_or_else(|| entry.elapsed_at(Utc::now().timestamp_millis()));
            selected_line(
                &format!(
                    "{} {marker} {}  {}",
                    format_clock(entry.started_at_ms, app.settings.timezone.as_deref()),
                    entry.display_title(),
                    format_duration(duration)
                ),
                app.entry_index == index,
                entry.status == TimerStatus::Cancelled,
            )
        })
        .collect::<Vec<_>>();
    frame.render_widget(Paragraph::new(lines), inner);
    for (row, (_, entry)) in visible.enumerate() {
        app.hit_regions.push(HitRegion {
            rect: Rect::new(inner.x, inner.y + row as u16, inner.width, 1),
            action: HitAction::OpenEntry(entry.id.clone()),
        });
    }
}

fn render_timer(frame: &mut Frame<'_>, app: &mut App, area: Rect) {
    let block = panel("Timer", app.pane == Pane::Right);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if let Some(timer) = &app.active {
        let now = Utc::now().timestamp_millis();
        let remaining = app
            .active_remaining()
            .unwrap_or_else(|| timer.remaining_at(now));
        let status = timer.status.label();
        let project = timer
            .project_id
            .as_ref()
            .and_then(|id| app.projects.iter().find(|project| &project.id == id))
            .map(|p| p.name.as_str())
            .unwrap_or("Loose work");
        let cycle = app.db.completed_focus_count().unwrap_or(0) % app.settings.long_break_every + 1;
        let planned_end = planned_end_ms(timer, now, remaining);
        let (completed, focused, breaks) = today_totals(&app.today_entries);
        let text = vec![
            Line::styled(
                format_duration(remaining),
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
            ),
            Line::styled(
                timer.entry_type.label(),
                Style::default()
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD),
            ),
            Line::raw(timer.display_title()),
            Line::styled(format!("{project} · {status}"), Style::default().fg(MUTED)),
            Line::raw(""),
            Line::raw(format!("Cycle {cycle}/{}", app.settings.long_break_every)),
            Line::raw(format!(
                "Planned end {}",
                format_clock(planned_end, app.settings.timezone.as_deref())
            )),
            Line::raw(format!(
                "Elapsed {}",
                format_duration(
                    app.active_elapsed()
                        .unwrap_or_else(|| timer.elapsed_at(now))
                )
            )),
            Line::raw(format!(
                "Today {completed} · {} focused",
                format_duration(focused)
            )),
            Line::raw(format!("Breaks {}", format_duration(breaks))),
            Line::raw(""),
            Line::styled(
                if timer.status == TimerStatus::Paused {
                    "Space resume · c complete · x cancel"
                } else {
                    "Space pause · c complete · x cancel"
                },
                Style::default().fg(MUTED),
            ),
        ];
        frame.render_widget(
            Paragraph::new(text)
                .alignment(Alignment::Center)
                .wrap(Wrap { trim: true }),
            inner,
        );
        if inner.height > 3 {
            let buttons = Layout::horizontal([Constraint::Ratio(1, 3); 3]).split(Rect::new(
                inner.x,
                inner.bottom() - 1,
                inner.width,
                1,
            ));
            let toggle = if timer.status == TimerStatus::Paused {
                " Resume "
            } else {
                " Pause "
            };
            for (rect, label, action) in [
                (buttons[0], toggle, HitAction::ToggleTimer),
                (buttons[1], " Complete ", HitAction::CompleteTimer),
                (buttons[2], " Cancel ", HitAction::CancelTimer),
            ] {
                frame.render_widget(
                    Paragraph::new(label)
                        .alignment(Alignment::Center)
                        .style(Style::default().fg(ACCENT).bg(ACTIVE_BG)),
                    rect,
                );
                app.hit_regions.push(HitRegion { rect, action });
            }
        }
    } else {
        let (completed, seconds, breaks) = today_totals(&app.today_entries);
        frame.render_widget(
            Paragraph::new(vec![
                Line::styled(
                    "Ready to focus",
                    Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                ),
                Line::raw(""),
                Line::raw(format!("Today: {completed} sessions")),
                Line::raw(format!("Focused: {}", format_duration(seconds))),
                Line::raw(format!("Breaks: {}", format_duration(breaks))),
                Line::raw(""),
                Line::styled("Press s to start", Style::default().fg(MUTED)),
            ])
            .alignment(Alignment::Center),
            inner,
        );
        if inner.height > 3 {
            let rect = Rect::new(
                inner.x + inner.width / 4,
                inner.bottom() - 2,
                inner.width / 2,
                1,
            );
            frame.render_widget(
                Paragraph::new(" Start focus ")
                    .alignment(Alignment::Center)
                    .style(
                        Style::default()
                            .fg(Color::Black)
                            .bg(ACCENT)
                            .add_modifier(Modifier::BOLD),
                    ),
                rect,
            );
            app.hit_regions.push(HitRegion {
                rect,
                action: HitAction::Start,
            });
        }
    }
}

fn today_totals(entries: &[TimerEntry]) -> (usize, i64, i64) {
    let completed = entries
        .iter()
        .filter(|entry| {
            entry.entry_type == EntryType::Focus && entry.status == TimerStatus::Completed
        })
        .count();
    let focused = entries
        .iter()
        .filter(|entry| {
            entry.entry_type == EntryType::Focus && entry.status == TimerStatus::Completed
        })
        .map(|entry| entry.elapsed_seconds.unwrap_or(0))
        .sum();
    let now = Utc::now().timestamp_millis();
    let breaks = entries
        .iter()
        .filter(|entry| entry.entry_type != EntryType::Focus)
        .map(|entry| {
            entry
                .elapsed_seconds
                .unwrap_or_else(|| entry.elapsed_at(now))
        })
        .sum();
    (completed, focused, breaks)
}

fn planned_end_ms(timer: &TimerEntry, now_ms: i64, remaining_seconds: i64) -> i64 {
    if timer.status == TimerStatus::Paused {
        now_ms.saturating_add(remaining_seconds.saturating_mul(1000))
    } else {
        timer.started_at_ms.saturating_add(
            timer
                .planned_duration_seconds
                .saturating_add(timer.paused_seconds)
                .saturating_mul(1000),
        )
    }
}

fn render_calendar(frame: &mut Frame<'_>, app: &mut App, area: Rect) {
    let [tabs, body] = Layout::vertical([Constraint::Length(3), Constraint::Min(1)]).areas(area);
    render_calendar_tabs(frame, app, tabs);
    match app.calendar_mode {
        CalendarMode::Month => render_month(frame, app, body),
        CalendarMode::Week => render_week(frame, app, body),
        CalendarMode::Day => render_day(frame, app, body),
        CalendarMode::Agenda => render_agenda(frame, app, body),
    }
}

fn render_calendar_tabs(frame: &mut Frame<'_>, app: &mut App, area: Rect) {
    let mut spans = vec![
        Span::styled(" ‹ ", Style::default().fg(ACCENT)),
        Span::raw(" "),
    ];
    app.hit_regions.push(HitRegion {
        rect: Rect::new(area.x + 1, area.y + 1, 3, 1),
        action: HitAction::CalendarPrevious,
    });
    let label = match app.calendar_mode {
        CalendarMode::Month => app.calendar_date.format("%B %Y").to_string(),
        CalendarMode::Week => format!(
            "Week of {}",
            week_start(app.calendar_date, app.settings.week_starts_on).format("%b %-d")
        ),
        _ => app.calendar_date.format("%A, %B %-d").to_string(),
    };
    spans.push(Span::styled(
        format!("{label:^24}"),
        Style::default().add_modifier(Modifier::BOLD),
    ));
    spans.push(Span::raw(" "));
    spans.push(Span::styled(" › ", Style::default().fg(ACCENT)));
    app.hit_regions.push(HitRegion {
        rect: Rect::new(area.x + 30, area.y + 1, 3, 1),
        action: HitAction::CalendarNext,
    });
    let mut x = area.x + 33;
    for mode in [
        CalendarMode::Month,
        CalendarMode::Week,
        CalendarMode::Day,
        CalendarMode::Agenda,
    ] {
        let name = format!(" {} ", mode.label());
        let width = name.len() as u16;
        spans.push(Span::styled(
            name,
            if app.calendar_mode == mode {
                Style::default().fg(Color::Black).bg(ACCENT)
            } else {
                Style::default().fg(MUTED)
            },
        ));
        app.hit_regions.push(HitRegion {
            rect: Rect::new(x, area.y + 1, width, 1),
            action: HitAction::CalendarMode(mode),
        });
        x += width;
    }
    frame.render_widget(
        Paragraph::new(Line::from(spans)).block(panel("History", false)),
        area,
    );
}

fn render_month(frame: &mut Frame<'_>, app: &mut App, area: Rect) {
    let first = app.calendar_date.with_day(1).unwrap();
    let offset = weekday_offset(first, app.settings.week_starts_on);
    let grid_start = first - chrono::Duration::days(offset as i64);
    let [weekday_area, grid_area] =
        Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).areas(area);
    let columns = Layout::horizontal([Constraint::Ratio(1, 7); 7]).split(weekday_area);
    let names = if app.settings.week_starts_on == 0 {
        ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
    } else {
        ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
    };
    for (rect, name) in columns.iter().zip(names) {
        frame.render_widget(
            Paragraph::new(name)
                .alignment(Alignment::Center)
                .style(Style::default().fg(MUTED)),
            *rect,
        );
    }
    let rows = Layout::vertical([Constraint::Ratio(1, 6); 6]).split(grid_area);
    let totals = focus_totals(&app.history_entries, app);
    let baseline_start = app.calendar_date - chrono::Duration::days(84);
    let baseline_max = totals
        .iter()
        .filter(|(date, _)| **date >= baseline_start && **date < app.calendar_date)
        .map(|(_, (_, seconds))| *seconds)
        .max()
        .unwrap_or_else(|| {
            totals
                .values()
                .map(|(_, seconds)| *seconds)
                .max()
                .unwrap_or(1)
        });
    for week in 0..6 {
        let cols = Layout::horizontal([Constraint::Ratio(1, 7); 7]).split(rows[week]);
        for day in 0..7 {
            let date = grid_start + chrono::Duration::days((week * 7 + day) as i64);
            let (count, seconds) = totals.get(&date).copied().unwrap_or((0, 0));
            let selected = date == app.calendar_date;
            let in_month = date.month() == first.month();
            let intensity = if baseline_max == 0 {
                0
            } else {
                (seconds * 4 / baseline_max).clamp(0, 4) as usize
            };
            let bg = [
                PANEL_BG,
                Color::Rgb(21, 42, 52),
                Color::Rgb(25, 62, 76),
                Color::Rgb(31, 86, 105),
                Color::Rgb(42, 116, 141),
            ][intensity];
            let style = if in_month {
                Style::default().fg(Color::White).bg(bg)
            } else {
                Style::default().fg(Color::DarkGray).bg(PANEL_BG)
            };
            let compact = cols[day].height < 4;
            let inner = if compact {
                cols[day]
            } else {
                let block = Block::bordered()
                    .border_style(if selected {
                        Style::default().fg(Color::Yellow)
                    } else {
                        Style::default().fg(Color::Rgb(42, 48, 58))
                    })
                    .style(style);
                let inner = block.inner(cols[day]);
                frame.render_widget(block, cols[day]);
                inner
            };
            let cell_style = if compact && selected {
                style.fg(Color::Yellow).add_modifier(Modifier::BOLD)
            } else {
                style
            };
            frame.render_widget(
                Paragraph::new(vec![
                    Line::styled(
                        format!("{:>2}", date.day()),
                        Style::default().add_modifier(if selected {
                            Modifier::BOLD
                        } else {
                            Modifier::empty()
                        }),
                    ),
                    Line::raw(if count > 0 {
                        format!("{count} · {}m", seconds / 60)
                    } else {
                        String::new()
                    }),
                ])
                .alignment(Alignment::Left)
                .style(cell_style),
                inner,
            );
            app.hit_regions.push(HitRegion {
                rect: cols[day],
                action: HitAction::OpenDate(date),
            });
        }
    }
}

fn render_week(frame: &mut Frame<'_>, app: &mut App, area: Rect) {
    let start = week_start(app.calendar_date, app.settings.week_starts_on);
    let [axis, days_area] =
        Layout::horizontal([Constraint::Length(7), Constraint::Min(1)]).areas(area);
    let day_cols = Layout::horizontal([Constraint::Ratio(1, 7); 7]).split(days_area);
    let visible_hours = area
        .height
        .saturating_sub(2)
        .min(12)
        .min(24_u16.saturating_sub(app.calendar_hour));
    let axis_lines = (0..visible_hours)
        .map(|row| {
            Line::styled(
                format!("{:02}:00", app.calendar_hour + row),
                Style::default().fg(MUTED),
            )
        })
        .collect::<Vec<_>>();
    frame.render_widget(
        Paragraph::new(axis_lines).block(Block::bordered().title(" Time ")),
        axis,
    );
    for day in 0..7 {
        let date = start + chrono::Duration::days(day as i64);
        let rect = day_cols[day];
        let inner = Rect::new(
            rect.x + 1,
            rect.y + 1,
            rect.width.saturating_sub(2),
            rect.height.saturating_sub(2),
        );
        frame.render_widget(
            Block::bordered()
                .title(format!(" {} {} ", date.format("%a"), date.day()))
                .border_style(if date == app.calendar_date {
                    Style::default().fg(ACCENT)
                } else {
                    Style::default().fg(Color::DarkGray)
                }),
            rect,
        );
        let mut lines = vec![Line::raw(""); visible_hours as usize];
        let mut overlaps = vec![0_usize; visible_hours as usize];
        let day_entries = timeline_entries_for_date(&app.history_entries, date, app);
        let (day_start, day_end) = day_bounds(date, app.settings.timezone.as_deref())
            .unwrap_or((i64::MIN / 2, i64::MAX / 2));
        for entry in day_entries {
            let finish = entry
                .finished_at_ms
                .unwrap_or(entry.started_at_ms + entry.planned_duration_seconds * 1000);
            let clipped_start = entry.started_at_ms.max(day_start);
            let clipped_finish = finish.min(day_end).max(clipped_start + 1);
            let start_hour = ((clipped_start - day_start) / 3_600_000).clamp(0, 23) as u16;
            let end_hour = (((clipped_finish - day_start) + 3_599_999) / 3_600_000)
                .clamp(i64::from(start_hour + 1), 24) as u16;
            let visible_start = start_hour.max(app.calendar_hour);
            let visible_end = end_hour.min(app.calendar_hour + visible_hours);
            for hour in visible_start..visible_end {
                let row = (hour - app.calendar_hour) as usize;
                let label = if hour == visible_start {
                    format!("■ {}", entry.display_title())
                } else {
                    "│".to_owned()
                };
                overlaps[row] += 1;
                let label = if overlaps[row] > 1 {
                    let first = lines[row]
                        .spans
                        .first()
                        .map(|span| span.content.as_ref())
                        .unwrap_or("■");
                    let first = first.split(" +").next().unwrap_or(first);
                    format!("{first} +{}", overlaps[row] - 1)
                } else {
                    label
                };
                lines[row] = Line::styled(
                    label,
                    Style::default().fg(if entry.entry_type == EntryType::Focus {
                        ACCENT
                    } else {
                        Color::Green
                    }),
                );
                app.hit_regions.push(HitRegion {
                    rect: Rect::new(inner.x, inner.y + row as u16, inner.width, 1),
                    action: HitAction::OpenEntry(entry.id.clone()),
                });
            }
        }
        frame.render_widget(Paragraph::new(lines), inner);
        app.hit_regions.push(HitRegion {
            rect: Rect::new(rect.x, rect.y, rect.width, 1),
            action: HitAction::OpenDate(date),
        });
    }
}

fn render_day(frame: &mut Frame<'_>, app: &mut App, area: Rect) {
    let [list, summary] =
        Layout::horizontal([Constraint::Percentage(62), Constraint::Percentage(38)]).areas(area);
    let entries = timeline_entries_for_date(&app.history_entries, app.calendar_date, app)
        .into_iter()
        .cloned()
        .collect::<Vec<_>>();
    let attributed = app
        .entries_on_selected_day()
        .into_iter()
        .cloned()
        .collect::<Vec<_>>();
    render_entry_list(frame, app, list, "Day timeline", &entries, true);
    let completed = attributed
        .iter()
        .filter(|e| e.entry_type == EntryType::Focus && e.status == TimerStatus::Completed)
        .count();
    let focus: i64 = attributed
        .iter()
        .filter(|e| e.entry_type == EntryType::Focus && e.status == TimerStatus::Completed)
        .map(|e| e.elapsed_seconds.unwrap_or(0))
        .sum();
    let partial: i64 = attributed
        .iter()
        .filter(|e| e.entry_type == EntryType::Focus && e.status == TimerStatus::Cancelled)
        .map(|e| e.elapsed_seconds.unwrap_or(0))
        .sum();
    let breaks: i64 = attributed
        .iter()
        .filter(|e| e.entry_type != EntryType::Focus)
        .map(|e| e.elapsed_seconds.unwrap_or(0))
        .sum();
    let pauses: i64 = attributed.iter().map(|e| e.paused_seconds).sum();
    let first = attributed
        .first()
        .map(|e| format_clock(e.started_at_ms, app.settings.timezone.as_deref()))
        .unwrap_or_else(|| "—".into());
    let last = attributed
        .iter()
        .filter_map(|e| e.finished_at_ms)
        .max()
        .map(|value| format_clock(value, app.settings.timezone.as_deref()))
        .unwrap_or_else(|| "—".into());
    let mut groups: BTreeMap<String, (i64, i64)> = BTreeMap::new();
    let mut task_groups: BTreeMap<String, (String, i64, i64)> = BTreeMap::new();
    for entry in attributed
        .iter()
        .filter(|e| e.entry_type == EntryType::Focus && e.status == TimerStatus::Completed)
    {
        let project = entry
            .project_id
            .as_ref()
            .and_then(|id| app.projects.iter().find(|p| &p.id == id))
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "Loose work".into());
        let value = groups.entry(project).or_insert((0, 0));
        value.0 += 1;
        value.1 += entry.elapsed_seconds.unwrap_or(0);
        let label = entry.title.clone().unwrap_or_else(|| "Untitled".into());
        let key = entry
            .task_id
            .as_ref()
            .map(|id| format!("task:{id}"))
            .unwrap_or_else(|| format!("ad-hoc:{label}"));
        let task_value = task_groups.entry(key).or_insert((label, 0, 0));
        task_value.1 += 1;
        task_value.2 += entry.elapsed_seconds.unwrap_or(0);
    }
    let block = panel("Summary", false);
    let inner = block.inner(summary);
    frame.render_widget(block, summary);
    let mut summary_lines = vec![
        Line::styled(
            app.calendar_date.format("%A, %B %-d").to_string(),
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ),
        Line::raw(""),
        Line::raw(format!("Completed: {completed}")),
        Line::raw(format!("Focused: {}", format_duration(focus))),
        Line::raw(format!("Partial: {}", format_duration(partial))),
        Line::raw(format!("Breaks: {}", format_duration(breaks))),
        Line::raw(format!("Paused: {}", format_duration(pauses))),
        Line::raw(format!("First / last: {first} / {last}")),
        Line::raw(""),
        Line::styled(
            "By project",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ),
    ];
    for (project, (count, seconds)) in groups {
        summary_lines.push(Line::raw(format!(
            "{project}: {count} · {}",
            format_duration(seconds)
        )));
    }
    summary_lines.push(Line::styled(
        "By task",
        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
    ));
    let mut duplicate_labels = HashMap::new();
    for (label, _, _) in task_groups.values() {
        *duplicate_labels.entry(label.clone()).or_insert(0_usize) += 1;
    }
    for (key, (task, count, seconds)) in task_groups {
        let suffix = if duplicate_labels.get(&task).copied().unwrap_or(0) > 1 {
            format!(
                " · {}",
                key.trim_start_matches("task:")
                    .chars()
                    .take(6)
                    .collect::<String>()
            )
        } else {
            String::new()
        };
        summary_lines.push(Line::raw(format!(
            "{task}{suffix}: {count} · {}",
            format_duration(seconds)
        )));
    }
    summary_lines.extend([
        Line::raw(""),
        Line::styled(
            "j/k select · Enter details · h month",
            Style::default().fg(MUTED),
        ),
    ]);
    frame.render_widget(Paragraph::new(summary_lines), inner);
}

fn render_agenda(frame: &mut Frame<'_>, app: &mut App, area: Rect) {
    let block = panel("Agenda", false);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let start = app.calendar_date - chrono::Duration::days(3);
    let agenda = app.agenda_entries();
    let mut rows: Vec<(Line<'static>, Option<(usize, String)>)> = Vec::new();
    for offset in 0..7 {
        let date = start + chrono::Duration::days(offset);
        rows.push((
            Line::styled(
                date.format("%A, %b %-d").to_string(),
                Style::default()
                    .fg(if date == app.calendar_date {
                        Color::Yellow
                    } else {
                        ACCENT
                    })
                    .add_modifier(Modifier::BOLD),
            ),
            None,
        ));
        for (index, entry) in agenda.iter().enumerate().filter(|(_, entry)| {
            timestamp_date(entry.started_at_ms, app.settings.timezone.as_deref()) == date
        }) {
            rows.push((
                selected_line(
                    &format!(
                        "{}  {}  {}",
                        format_clock(entry.started_at_ms, app.settings.timezone.as_deref()),
                        entry.display_title(),
                        entry.status.label()
                    ),
                    index == app.entry_index,
                    entry.status == TimerStatus::Cancelled,
                ),
                Some((index, entry.id.clone())),
            ));
        }
        rows.push((Line::raw(""), None));
    }
    let selected_row = rows
        .iter()
        .position(|(_, item)| item.as_ref().is_some_and(|(i, _)| *i == app.entry_index))
        .unwrap_or(0);
    let start_row = window_start(selected_row, rows.len(), inner.height as usize);
    let visible = rows
        .into_iter()
        .skip(start_row)
        .take(inner.height as usize)
        .collect::<Vec<_>>();
    let lines = visible
        .iter()
        .map(|(line, _)| line.clone())
        .collect::<Vec<_>>();
    frame.render_widget(Paragraph::new(lines), inner);
    for (row, (_, item)) in visible.iter().enumerate() {
        if let Some((_, id)) = item {
            app.hit_regions.push(HitRegion {
                rect: Rect::new(inner.x, inner.y + row as u16, inner.width, 1),
                action: HitAction::OpenEntry(id.clone()),
            });
        }
    }
}

fn render_settings(frame: &mut Frame<'_>, app: &mut App, area: Rect) {
    let [list, help] =
        Layout::horizontal([Constraint::Percentage(62), Constraint::Percentage(38)]).areas(area);
    let block = panel("Settings", true);
    let inner = block.inner(list);
    frame.render_widget(block, list);
    let values = [
        (
            "Focus duration",
            format!("{} min", app.settings.focus_seconds / 60),
        ),
        (
            "Short break",
            format!("{} min", app.settings.short_break_seconds / 60),
        ),
        (
            "Long break",
            format!("{} min", app.settings.long_break_seconds / 60),
        ),
        (
            "Long break every",
            format!("{} focuses", app.settings.long_break_every),
        ),
        (
            "Auto-start break",
            yes_no(app.settings.auto_start_break).into(),
        ),
        (
            "Auto-start focus",
            yes_no(app.settings.auto_start_focus).into(),
        ),
        (
            "Week starts",
            if app.settings.week_starts_on == 1 {
                "Monday".into()
            } else {
                "Sunday".into()
            },
        ),
        (
            "Timezone",
            app.settings
                .timezone
                .clone()
                .unwrap_or_else(|| "System".into()),
        ),
        ("Terminal bell", yes_no(app.settings.terminal_bell).into()),
        (
            "Left pane width",
            format!("{}%", app.settings.left_pane_percent),
        ),
        (
            "Middle pane width",
            format!("{}%", app.settings.middle_pane_percent),
        ),
    ];
    let lines = values
        .iter()
        .enumerate()
        .map(|(index, (name, value))| {
            selected_line(
                &format!("{name:<24} {value}"),
                app.setting_index == index,
                false,
            )
        })
        .collect::<Vec<_>>();
    frame.render_widget(Paragraph::new(lines), inner);
    for index in 0..values.len().min(inner.height as usize) {
        app.hit_regions.push(HitRegion {
            rect: Rect::new(inner.x, inner.y + index as u16, inner.width, 1),
            action: HitAction::SelectSetting(index),
        });
    }
    frame.render_widget(
        Paragraph::new(vec![
            Line::styled(
                "Everything is saved locally",
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
            ),
            Line::raw(""),
            Line::raw("Use j/k or click to select."),
            Line::raw("Use h/l or arrows to change."),
            Line::raw(""),
            Line::raw("Timer changes affect future sessions only."),
            Line::raw(format!("Database: {}", app.db.path().display())),
            Line::raw(""),
            Line::styled("Esc returns to Home → Today", Style::default().fg(MUTED)),
        ])
        .block(panel("Help", false))
        .wrap(Wrap { trim: true }),
        help,
    );
}

fn render_filter(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let rect = Rect::new(
        area.x + 2,
        area.bottom().saturating_sub(4),
        area.width.saturating_sub(4),
        3,
    );
    frame.render_widget(Clear, rect);
    frame.render_widget(
        Paragraph::new(format!("/{}", app.filter.as_deref().unwrap_or_default()))
            .block(Block::bordered().title(" Filter · Enter keep · Esc clear "))
            .style(Style::default().bg(PANEL_BG)),
        rect,
    );
}

fn render_modal(frame: &mut Frame<'_>, app: &mut App, area: Rect) {
    let Some(modal) = app.modal.clone() else {
        return;
    };
    match modal {
        Modal::QuickStart(form) => {
            let rect = centered(area, 64, 12);
            frame.render_widget(Clear, rect);
            let block = panel(
                "Quick Start · Enter start · Ctrl-S save task · Esc cancel",
                true,
            );
            let inner = block.inner(rect);
            frame.render_widget(block, rect);
            let project = form
                .project_index
                .checked_sub(1)
                .and_then(|i| app.projects.get(i))
                .map(|p| p.name.as_str())
                .unwrap_or("Loose work");
            let task = form
                .task_index
                .checked_sub(1)
                .and_then(|i| app.quick_tasks.get(i))
                .map(|t| t.title.as_str())
                .unwrap_or("Ad-hoc / unnamed");
            let fields = [
                ("Project", project.to_owned()),
                ("Saved task", task.to_owned()),
                (
                    "Title",
                    cursor_value(&form.title, form.field == 2, form.cursor),
                ),
                (
                    "Description",
                    cursor_value(&form.description, form.field == 3, form.cursor),
                ),
                (
                    "Duration",
                    cursor_value(&form.duration, form.field == 4, form.cursor),
                ),
            ];
            render_fields(frame, app, inner, &fields, form.field);
        }
        Modal::Project(form) => {
            let rect = centered(area, 64, 11);
            frame.render_widget(Clear, rect);
            let block = panel(
                if form.id.is_some() {
                    "Edit project · Enter save"
                } else {
                    "New project · Enter save"
                },
                true,
            );
            let inner = block.inner(rect);
            frame.render_widget(block, rect);
            let fields = [
                (
                    "Name",
                    cursor_value(&form.name, form.field == 0, form.cursor),
                ),
                (
                    "Description",
                    cursor_value(&form.description, form.field == 1, form.cursor),
                ),
                (
                    "Color",
                    cursor_value(&form.color, form.field == 2, form.cursor),
                ),
                (
                    "Status",
                    crate::model::ProjectStatus::ALL[form.status_index]
                        .label()
                        .into(),
                ),
            ];
            render_fields(frame, app, inner, &fields, form.field);
        }
        Modal::Task(form) => {
            let rect = centered(area, 66, 14);
            frame.render_widget(Clear, rect);
            let block = panel(
                if form.id.is_some() {
                    "Edit task · Enter save"
                } else {
                    "New task · Enter save"
                },
                true,
            );
            let inner = block.inner(rect);
            frame.render_widget(block, rect);
            let project = form
                .project_index
                .checked_sub(1)
                .and_then(|i| app.projects.get(i))
                .map(|p| p.name.as_str())
                .unwrap_or("Loose work");
            let fields = [
                ("Project", project.into()),
                (
                    "Title",
                    cursor_value(&form.title, form.field == 1, form.cursor),
                ),
                (
                    "Description",
                    cursor_value(&form.description, form.field == 2, form.cursor),
                ),
                (
                    "Status",
                    crate::model::TaskStatus::ALL[form.status_index]
                        .label()
                        .into(),
                ),
                (
                    "Priority 0-4",
                    cursor_value(&form.priority, form.field == 4, form.cursor),
                ),
                (
                    "Estimate",
                    cursor_value(&form.estimate, form.field == 5, form.cursor),
                ),
            ];
            render_fields(frame, app, inner, &fields, form.field);
        }
        Modal::Confirm { title, .. } => message_modal(
            frame,
            app,
            area,
            "Confirm",
            &title,
            "y / Enter confirm · n / Esc cancel",
            MessageButtons::new("Confirm", "Cancel", HitAction::CloseModal),
        ),
        Modal::BreakOffer(kind) => message_modal(
            frame,
            app,
            area,
            "Focus complete",
            &format!("Start a {} now?", kind.label().to_lowercase()),
            "y / Enter start · n / Esc skip",
            MessageButtons::new("Start", "Skip", HitAction::CloseModal),
        ),
        Modal::Recovery(entry) => message_modal(
            frame,
            app,
            area,
            "Timer finished while Pomo was closed",
            &format!(
                "{} passed its planned end. How should it be recorded?",
                entry.display_title()
            ),
            "Enter / p planned end · e keep extra elapsed",
            MessageButtons::new("Planned end", "Keep extra", HitAction::AlternateModal),
        ),
        Modal::JumpDate(input) => message_modal(
            frame,
            app,
            area,
            "Go to date",
            &format!("Date: {input}_"),
            "YYYY-MM-DD · Enter go · Esc cancel",
            MessageButtons::new("Go", "Cancel", HitAction::CloseModal),
        ),
        Modal::Palette { query, selected } => {
            let rect = centered(area, 62, 14);
            frame.render_widget(Clear, rect);
            let block = panel("Commands · type to search · Esc close", true);
            let inner = block.inner(rect);
            frame.render_widget(block, rect);
            let mut lines = vec![
                Line::styled(format!("> {query}_"), Style::default().fg(ACCENT)),
                Line::raw(""),
            ];
            let commands = palette_commands(&query);
            let height = inner.height.saturating_sub(2) as usize;
            let start = window_start(selected, commands.len(), height);
            for (index, command) in commands.iter().enumerate().skip(start).take(height) {
                lines.push(selected_line(
                    &format!("{:<28} {}", command.label, command.key),
                    index == selected,
                    false,
                ));
            }
            frame.render_widget(Paragraph::new(lines), inner);
        }
        Modal::Commands => {
            let rect = centered(area, 72, 22);
            frame.render_widget(Clear, rect);
            let block = panel("Commands · grouped key help · ? search · Esc close", true);
            let inner = block.inner(rect);
            frame.render_widget(block, rect);
            let columns = Layout::horizontal([
                Constraint::Percentage(48),
                Constraint::Length(2),
                Constraint::Percentage(48),
            ])
            .split(inner);
            for (column, groups) in [
                (columns[0], ["Destination", "Timer"]),
                (columns[2], ["Work", "View"]),
            ] {
                let mut lines = Vec::new();
                for group in groups {
                    lines.push(Line::styled(
                        group,
                        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                    ));
                    for command in COMMANDS
                        .iter()
                        .filter(|command| command.group == group && command.available(app))
                    {
                        lines.push(Line::raw(format!(" {:<7} {}", command.key, command.label)));
                    }
                    lines.push(Line::raw(""));
                }
                frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), column);
            }
            app.hit_regions.push(HitRegion {
                rect: Rect::new(inner.x, inner.bottom().saturating_sub(1), inner.width, 1),
                action: HitAction::CloseModal,
            });
        }
        Modal::EntryDetail(entry) => {
            let rect = centered(area, 72, 18);
            frame.render_widget(Clear, rect);
            let block = panel("Entry detail · Esc/h close", true);
            let inner = block.inner(rect);
            frame.render_widget(block, rect);
            frame.render_widget(
                Paragraph::new(vec![
                    Line::styled(
                        entry.display_title(),
                        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                    ),
                    Line::raw(format!(
                        "{} · {}",
                        entry.entry_type.label(),
                        entry.status.label()
                    )),
                    Line::raw(""),
                    Line::raw(
                        entry
                            .description
                            .clone()
                            .unwrap_or_else(|| "No description".into()),
                    ),
                    Line::raw(""),
                    Line::raw(format!(
                        "Started: {}",
                        format_clock(entry.started_at_ms, app.settings.timezone.as_deref())
                    )),
                    Line::raw(format!(
                        "Planned: {}",
                        format_duration(entry.planned_duration_seconds)
                    )),
                    Line::raw(format!(
                        "Elapsed: {}",
                        format_duration(
                            entry
                                .elapsed_seconds
                                .unwrap_or_else(|| entry.elapsed_at(Utc::now().timestamp_millis()))
                        )
                    )),
                    Line::raw(format!("Paused: {}", format_duration(entry.paused_seconds))),
                    Line::raw(format!("Active: {}", yes_no(entry.is_active()))),
                    Line::raw(format!("Task: {}", entry.task_id.as_deref().unwrap_or("—"))),
                    Line::raw(format!(
                        "Last resumed: {}",
                        entry
                            .last_resumed_at_ms
                            .map(|value| format_clock(value, app.settings.timezone.as_deref()))
                            .unwrap_or_else(|| "—".into())
                    )),
                    Line::raw(format!(
                        "Finished: {}",
                        entry
                            .finished_at_ms
                            .map(|value| format_clock(value, app.settings.timezone.as_deref()))
                            .unwrap_or_else(|| "—".into())
                    )),
                    Line::raw(""),
                    Line::styled(format!("ID {}", entry.id), Style::default().fg(MUTED)),
                ])
                .wrap(Wrap { trim: true }),
                inner,
            );
            let close = Rect::new(inner.x, inner.bottom().saturating_sub(1), inner.width, 1);
            frame.render_widget(
                Paragraph::new(" Close ")
                    .alignment(Alignment::Center)
                    .style(Style::default().fg(Color::Gray).bg(ACTIVE_BG)),
                close,
            );
            app.hit_regions.push(HitRegion {
                rect: close,
                action: HitAction::CloseModal,
            });
        }
        Modal::Timezone(input) => message_modal(
            frame,
            app,
            area,
            "Timezone",
            &format!("IANA timezone: {input}_"),
            "Examples: America/New_York, Europe/London · empty = system",
            MessageButtons::new("Save", "Cancel", HitAction::CloseModal),
        ),
        Modal::Command(input) => message_modal(
            frame,
            app,
            area,
            "Command",
            &format!(":{input}_"),
            "start · edit · go today/projects/calendar/settings",
            MessageButtons::new("Run", "Cancel", HitAction::CloseModal),
        ),
    }
}

fn render_fields(
    frame: &mut Frame<'_>,
    app: &mut App,
    inner: Rect,
    fields: &[(&str, String)],
    selected: usize,
) {
    let mut lines = Vec::new();
    for (index, (name, value)) in fields.iter().enumerate() {
        lines.push(selected_line(
            &format!("{name:<14}  {value}",),
            index == selected,
            false,
        ));
        if index < inner.height as usize {
            app.hit_regions.push(HitRegion {
                rect: Rect::new(inner.x, inner.y + index as u16, inner.width, 1),
                action: HitAction::FormField(index),
            });
        }
    }
    lines.push(Line::raw(""));
    lines.push(Line::styled(
        "Tab/j/k fields · h/l choices · type text",
        Style::default().fg(MUTED),
    ));
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
    if inner.height > 2 {
        let button_rects =
            Layout::horizontal([Constraint::Percentage(70), Constraint::Percentage(30)])
                .split(Rect::new(inner.x, inner.bottom() - 1, inner.width, 1));
        frame.render_widget(
            Paragraph::new(" Save / Start ")
                .alignment(Alignment::Center)
                .style(Style::default().fg(Color::Black).bg(ACCENT)),
            button_rects[0],
        );
        frame.render_widget(
            Paragraph::new(" Cancel ")
                .alignment(Alignment::Center)
                .style(Style::default().fg(Color::Gray).bg(ACTIVE_BG)),
            button_rects[1],
        );
        app.hit_regions.push(HitRegion {
            rect: button_rects[0],
            action: HitAction::SubmitModal,
        });
        app.hit_regions.push(HitRegion {
            rect: button_rects[1],
            action: HitAction::CloseModal,
        });
    }
}
fn cursor_value(value: &str, selected: bool, cursor: usize) -> String {
    if !selected {
        return value.to_owned();
    }
    let index = value
        .char_indices()
        .nth(cursor)
        .map(|(index, _)| index)
        .unwrap_or(value.len());
    let mut rendered = value.to_owned();
    rendered.insert(index, '_');
    rendered
}
struct MessageButtons {
    primary: &'static str,
    secondary: &'static str,
    secondary_action: HitAction,
}
impl MessageButtons {
    fn new(primary: &'static str, secondary: &'static str, secondary_action: HitAction) -> Self {
        Self {
            primary,
            secondary,
            secondary_action,
        }
    }
}
fn message_modal(
    frame: &mut Frame<'_>,
    app: &mut App,
    area: Rect,
    title: &str,
    message: &str,
    hint: &str,
    buttons: MessageButtons,
) {
    let rect = centered(area, 66, 9);
    frame.render_widget(Clear, rect);
    frame.render_widget(
        Paragraph::new(vec![
            Line::raw(""),
            Line::styled(
                message,
                Style::default()
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD),
            ),
            Line::raw(""),
            Line::styled(hint, Style::default().fg(MUTED)),
        ])
        .alignment(Alignment::Center)
        .wrap(Wrap { trim: true })
        .block(panel(title, true)),
        rect,
    );
    let inner = rect.inner(ratatui::layout::Margin {
        horizontal: 1,
        vertical: 1,
    });
    if inner.height > 0 {
        let button_rects =
            Layout::horizontal([Constraint::Percentage(70), Constraint::Percentage(30)])
                .split(Rect::new(inner.x, inner.bottom() - 1, inner.width, 1));
        frame.render_widget(
            Paragraph::new(format!(" {} ", buttons.primary))
                .alignment(Alignment::Center)
                .style(Style::default().fg(Color::Black).bg(ACCENT)),
            button_rects[0],
        );
        frame.render_widget(
            Paragraph::new(format!(" {} ", buttons.secondary))
                .alignment(Alignment::Center)
                .style(Style::default().fg(Color::Gray).bg(ACTIVE_BG)),
            button_rects[1],
        );
        app.hit_regions.push(HitRegion {
            rect: button_rects[0],
            action: HitAction::SubmitModal,
        });
        app.hit_regions.push(HitRegion {
            rect: button_rects[1],
            action: buttons.secondary_action,
        });
    }
}
fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width.saturating_sub(4));
    let height = height.min(area.height.saturating_sub(2));
    Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    )
}
fn window_start(selected: usize, len: usize, height: usize) -> usize {
    if height == 0 || len <= height {
        0
    } else {
        selected.saturating_sub(height / 2).min(len - height)
    }
}
fn selected_line(text: &str, selected: bool, muted: bool) -> Line<'static> {
    let prefix = if selected { "› " } else { "  " };
    Line::styled(
        format!("{prefix}{text}"),
        if selected {
            Style::default()
                .fg(Color::White)
                .bg(ACTIVE_BG)
                .add_modifier(Modifier::BOLD)
        } else if muted {
            Style::default().fg(MUTED)
        } else {
            Style::default().fg(Color::Gray)
        },
    )
}
fn yes_no(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}
fn weekday_offset(date: NaiveDate, week_start: u32) -> u32 {
    let weekday = date.weekday().num_days_from_sunday();
    (weekday + 7 - week_start) % 7
}
fn week_start(date: NaiveDate, week_start: u32) -> NaiveDate {
    date - chrono::Duration::days(weekday_offset(date, week_start) as i64)
}
fn focus_totals(entries: &[TimerEntry], app: &App) -> HashMap<NaiveDate, (i64, i64)> {
    let mut out = HashMap::new();
    for entry in entries
        .iter()
        .filter(|e| e.entry_type == EntryType::Focus && e.status == TimerStatus::Completed)
    {
        let date = timestamp_date(entry.started_at_ms, app.settings.timezone.as_deref());
        let value = out.entry(date).or_insert((0, 0));
        value.0 += 1;
        value.1 += entry.elapsed_seconds.unwrap_or(0);
    }
    out
}
fn timeline_entries_for_date<'a>(
    entries: &'a [TimerEntry],
    date: NaiveDate,
    app: &App,
) -> Vec<&'a TimerEntry> {
    let Ok((start, end)) = day_bounds(date, app.settings.timezone.as_deref()) else {
        return Vec::new();
    };
    entries
        .iter()
        .filter(|entry| {
            let finish = entry
                .finished_at_ms
                .unwrap_or_else(|| entry.started_at_ms + entry.planned_duration_seconds * 1000);
            entry.started_at_ms < end && finish > start
        })
        .collect()
}
fn timestamp_date(ms: i64, timezone: Option<&str>) -> NaiveDate {
    let utc = chrono::DateTime::from_timestamp_millis(ms).unwrap_or_else(Utc::now);
    if let Some(zone) = timezone.and_then(|z| z.parse::<chrono_tz::Tz>().ok()) {
        utc.with_timezone(&zone).date_naive()
    } else {
        utc.with_timezone(&Local).date_naive()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use crate::model::{NewFocus, ProjectDraft, ProjectStatus, TaskDraft, TaskStatus};
    use chrono::TimeZone;
    use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use ratatui::{Terminal, backend::TestBackend};
    use std::hash::{Hash, Hasher};
    fn app() -> App {
        let path = std::env::temp_dir().join(format!("pomo-ui-{}.db", uuid::Uuid::new_v4()));
        App::new(Database::open(path).unwrap()).unwrap()
    }
    fn render(width: u16, height: u16) -> String {
        let mut app = app();
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let buffer = terminal.backend().buffer();
        (0..height)
            .map(|y| {
                (0..width)
                    .map(|x| buffer[(x, y)].symbol().chars().next().unwrap_or(' '))
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
    fn draw_app(app: &mut App, width: u16, height: u16) {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, app)).unwrap();
    }
    fn render_app(app: &mut App, width: u16, height: u16) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, app)).unwrap();
        let buffer = terminal.backend().buffer();
        (0..height)
            .map(|y| {
                (0..width)
                    .map(|x| buffer[(x, y)].symbol().chars().next().unwrap_or(' '))
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
    fn click(app: &mut App, x: u16, y: u16) {
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: x,
            row: y,
            modifiers: KeyModifiers::NONE,
        })
        .unwrap();
    }
    #[test]
    fn renders_minimum_and_wide_layouts() {
        for (size_w, size_h) in [(80, 24), (120, 35), (180, 50)] {
            let screen = render(size_w, size_h);
            assert!(screen.contains("Today"));
            assert!(screen.contains("Projects"));
            assert!(screen.contains("Loose work"));
            if size_w >= 105 {
                assert!(screen.contains("Ready to focus"));
            }
        }
    }
    #[test]
    fn deterministic_frame_fingerprints_cover_supported_layouts() {
        let fingerprints = [(80, 24), (120, 35), (180, 50)].map(|(width, height)| {
            let screen = render(width, height);
            let stable_body = screen.lines().skip(2).collect::<Vec<_>>().join("\n");
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            stable_body.hash(&mut hasher);
            hasher.finish()
        });
        assert_eq!(
            fingerprints,
            [
                652_631_439_532_624_509,
                17_598_583_131_206_500_011,
                3_502_501_901_672_946_456,
            ]
        );
    }
    #[test]
    fn renders_resize_message() {
        assert!(render(79, 24).contains("at least 80×24"));
        assert!(render(80, 23).contains("at least 80×24"));
    }
    #[test]
    fn footer_clicks_and_divider_dragging_use_rendered_hit_regions() {
        let mut app = app();
        draw_app(&mut app, 120, 35);
        let settings = app
            .hit_regions
            .iter()
            .find(|hit| matches!(hit.action, HitAction::Navigate(Route::Settings)))
            .unwrap()
            .rect;
        click(&mut app, settings.x, settings.y);
        assert_eq!(app.route, Route::Settings);
        app.handle_key(crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Esc,
            KeyModifiers::NONE,
        ))
        .unwrap();
        draw_app(&mut app, 120, 35);
        let divider = app
            .hit_regions
            .iter()
            .find(|hit| matches!(hit.action, HitAction::Divider(Divider::Left)))
            .unwrap()
            .rect;
        let before = app.settings.left_pane_percent;
        click(&mut app, divider.x, divider.y);
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Drag(MouseButton::Left),
            column: app.content_rect.x + 35,
            row: divider.y,
            modifiers: KeyModifiers::NONE,
        })
        .unwrap();
        app.handle_mouse(MouseEvent {
            kind: MouseEventKind::Up(MouseButton::Left),
            column: app.content_rect.x + 35,
            row: divider.y,
            modifiers: KeyModifiers::NONE,
        })
        .unwrap();
        assert_ne!(app.settings.left_pane_percent, before);
        assert_eq!(
            app.db.settings().unwrap().left_pane_percent,
            app.settings.left_pane_percent
        );
    }

    #[test]
    fn mouse_can_start_and_control_a_timer() {
        let mut app = app();
        draw_app(&mut app, 120, 35);
        let start = app
            .hit_regions
            .iter()
            .find(|hit| matches!(hit.action, HitAction::Start))
            .unwrap()
            .rect;
        click(&mut app, start.x, start.y);
        assert!(matches!(app.modal, Some(Modal::QuickStart(_))));
        app.handle_key(crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Enter,
            KeyModifiers::NONE,
        ))
        .unwrap();
        draw_app(&mut app, 120, 35);
        let toggle = app
            .hit_regions
            .iter()
            .find(|hit| matches!(hit.action, HitAction::ToggleTimer))
            .unwrap()
            .rect;
        click(&mut app, toggle.x, toggle.y);
        assert_eq!(app.active.as_ref().unwrap().status, TimerStatus::Paused);
        draw_app(&mut app, 120, 35);
        let cancel = app
            .hit_regions
            .iter()
            .find(|hit| matches!(hit.action, HitAction::CancelTimer))
            .unwrap()
            .rect;
        click(&mut app, cancel.x, cancel.y);
        assert!(matches!(app.modal, Some(Modal::Confirm { .. })));
    }

    #[test]
    fn active_timer_shows_planned_end_and_modal_blocks_background_clicks() {
        let mut app = app();
        app.db.start_focus(&NewFocus::default()).unwrap();
        app.refresh().unwrap();
        app.pane = Pane::Right;
        let screen = render_app(&mut app, 120, 35);
        assert!(screen.contains("Planned end"));
        assert!(screen.contains("Today 0"));

        app.modal = Some(Modal::Confirm {
            title: "Do not navigate".into(),
            action: crate::app::ConfirmAction::CancelTimer,
        });
        draw_app(&mut app, 120, 35);
        let settings = app
            .hit_regions
            .iter()
            .find(|hit| matches!(hit.action, HitAction::Navigate(Route::Settings)))
            .unwrap()
            .rect;
        click(&mut app, settings.x, settings.y);
        assert_eq!(app.route, Route::Today);
        assert!(app.modal.is_some());
        let close = app
            .hit_regions
            .iter()
            .rev()
            .find(|hit| matches!(hit.action, HitAction::CloseModal))
            .unwrap()
            .rect;
        click(&mut app, close.x, close.y);
        assert!(app.modal.is_none());
    }

    #[test]
    fn minimum_month_calendar_keeps_all_six_week_rows_visible() {
        let mut app = app();
        app.route = Route::Calendar;
        app.calendar_mode = CalendarMode::Month;
        app.calendar_date = NaiveDate::from_ymd_opt(2026, 8, 16).unwrap();
        let screen = render_app(&mut app, 80, 24);
        for day in [" 3", "10", "17", "24", "31"] {
            assert!(
                screen.contains(day),
                "missing calendar row containing {day}"
            );
        }
    }

    #[test]
    fn minimum_command_and_week_views_are_complete_and_click_aligned() {
        let mut app = app();
        app.route = Route::Calendar;
        app.modal = Some(Modal::Commands);
        let commands = render_app(&mut app, 80, 24);
        assert!(commands.contains("Jump to date"));
        assert!(!commands.contains("Pause or resume"));
        assert!(!commands.contains("Add project"));

        app.modal = None;
        app.route = Route::Calendar;
        app.calendar_mode = CalendarMode::Week;
        app.calendar_hour = 8;
        let week = render_app(&mut app, 80, 24);
        assert!(week.contains("08:00"));
        let day_tab = app
            .hit_regions
            .iter()
            .find(|hit| matches!(hit.action, HitAction::CalendarMode(CalendarMode::Day)))
            .unwrap()
            .rect;
        click(&mut app, day_tab.x, day_tab.y);
        assert_eq!(app.calendar_mode, CalendarMode::Day);
    }

    #[test]
    fn recovery_has_two_mouse_choices_and_week_reports_overlaps() {
        let mut app = app();
        let date = NaiveDate::from_ymd_opt(2026, 8, 16).unwrap();
        app.settings.timezone = Some("UTC".into());
        app.db.save_settings(&app.settings).unwrap();
        let (day_start, _) = day_bounds(date, Some("UTC")).unwrap();
        app.db
            .start_focus_at(
                &NewFocus {
                    duration_seconds: Some(60),
                    ..NewFocus::default()
                },
                day_start,
            )
            .unwrap();
        app.refresh().unwrap();
        let active = app.active.clone().unwrap();
        app.modal = Some(Modal::Recovery(active));
        draw_app(&mut app, 120, 35);
        let extra = app
            .hit_regions
            .iter()
            .rev()
            .find(|hit| matches!(hit.action, HitAction::AlternateModal))
            .unwrap()
            .rect;
        click(&mut app, extra.x, extra.y);
        assert!(matches!(app.modal, Some(Modal::BreakOffer(_))));

        app.modal = None;
        for (start, finish) in [
            (day_start + 8 * 3_600_000, day_start + 10 * 3_600_000),
            (
                day_start + 8 * 3_600_000 + 900_000,
                day_start + 9 * 3_600_000,
            ),
        ] {
            app.db.start_focus_at(&NewFocus::default(), start).unwrap();
            app.db.complete_at(finish, false).unwrap();
        }
        app.route = Route::Calendar;
        app.calendar_mode = CalendarMode::Week;
        app.calendar_date = date;
        app.calendar_hour = 8;
        app.load_history().unwrap();
        let screen = render_app(&mut app, 120, 35);
        assert!(screen.contains("+1"));
    }

    #[test]
    fn paused_planned_end_moves_and_today_totals_include_breaks() {
        let mut app = app();
        app.db
            .start_focus_at(
                &NewFocus {
                    duration_seconds: Some(100),
                    ..NewFocus::default()
                },
                1_000,
            )
            .unwrap();
        let paused = app.db.pause_at(11_000).unwrap();
        let first = planned_end_ms(&paused, 20_000, 90);
        let later = planned_end_ms(&paused, 30_000, 90);
        assert_eq!(later - first, 10_000);
        app.db.cancel_at(12_000).unwrap();
        app.db
            .start_break_at(EntryType::ShortBreak, 20_000)
            .unwrap();
        app.db.cancel_at(50_000).unwrap();
        let entries = app.db.entries_between(0, 100_000).unwrap();
        let (_, _, breaks) = today_totals(&entries);
        assert_eq!(breaks, 30);
    }

    #[test]
    fn day_summary_keeps_same_title_tasks_separate_by_identity() {
        let mut app = app();
        app.settings.timezone = Some("UTC".into());
        app.db.save_settings(&app.settings).unwrap();
        let mut task_ids = Vec::new();
        for project_name in ["One", "Two"] {
            let project = app
                .db
                .create_project(&ProjectDraft {
                    name: project_name.into(),
                    description: None,
                    color: None,
                    status: ProjectStatus::Active,
                })
                .unwrap();
            task_ids.push(
                app.db
                    .create_task(&TaskDraft {
                        project_id: Some(project),
                        title: "Same".into(),
                        description: None,
                        status: TaskStatus::Todo,
                        priority: None,
                        estimate_pomodoros: None,
                    })
                    .unwrap(),
            );
        }
        let date = NaiveDate::from_ymd_opt(2026, 8, 16).unwrap();
        let (start, _) = day_bounds(date, Some("UTC")).unwrap();
        for (index, task_id) in task_ids.iter().enumerate() {
            let began = start + (index as i64 + 8) * 3_600_000;
            app.db
                .start_focus_at(
                    &NewFocus {
                        task_id: Some(task_id.clone()),
                        duration_seconds: Some(60),
                        ..NewFocus::default()
                    },
                    began,
                )
                .unwrap();
            app.db.complete_at(began + 60_000, false).unwrap();
        }
        app.route = Route::Calendar;
        app.calendar_mode = CalendarMode::Day;
        app.calendar_date = date;
        app.refresh().unwrap();
        app.load_history().unwrap();
        let screen = render_app(&mut app, 120, 35);
        for task_id in task_ids {
            assert!(screen.contains(&task_id[..6]));
        }
    }

    #[test]
    fn midnight_spanning_entry_is_visible_but_not_double_attributed() {
        let path = std::env::temp_dir().join(format!("pomo-midnight-{}.db", uuid::Uuid::new_v4()));
        let mut db = Database::open(path).unwrap();
        let mut settings = db.settings().unwrap();
        settings.timezone = Some("UTC".into());
        db.save_settings(&settings).unwrap();
        let start = Utc
            .with_ymd_and_hms(2026, 1, 1, 23, 55, 0)
            .single()
            .unwrap()
            .timestamp_millis();
        db.start_focus_at(
            &NewFocus {
                duration_seconds: Some(1200),
                ..NewFocus::default()
            },
            start,
        )
        .unwrap();
        db.complete_at(start + 1_200_000, false).unwrap();
        let mut app = App::new(db).unwrap();
        app.calendar_date = NaiveDate::from_ymd_opt(2026, 1, 2).unwrap();
        app.load_history().unwrap();
        assert_eq!(
            timeline_entries_for_date(&app.history_entries, app.calendar_date, &app).len(),
            1
        );
        assert_eq!(app.entries_on_selected_day().len(), 0);
    }
}
