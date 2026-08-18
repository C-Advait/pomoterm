mod app;
mod db;
mod model;
mod terminal;
mod ui;

use std::{env, process::ExitCode, time::Duration};

use anyhow::{Result, bail};
use crossterm::event::{self, Event, KeyEventKind};

use crate::{app::App, db::Database, terminal::TerminalSession};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("pomo: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let mut args = env::args().skip(1);
    if let Some(argument) = args.next() {
        if args.next().is_some() {
            bail!("only --help and --version are supported; run `pomo --help`");
        }
        match argument.as_str() {
            "--help" | "-h" => {
                println!(
                    "pomo {}\n\nUSAGE:\n    pomo\n\nPomo opens Home → Today. All timers, projects, history, and settings are managed inside the terminal interface.\n\nOPTIONS:\n    -h, --help       Print help\n    -V, --version    Print version",
                    env!("CARGO_PKG_VERSION")
                );
                return Ok(());
            }
            "--version" | "-V" => {
                println!("pomo {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            _ => bail!("unknown argument `{argument}`; run `pomo --help`"),
        }
    }

    let database = Database::open_default()?;
    let mut app = App::new(database)?;
    let mut session = TerminalSession::enter()?;
    loop {
        session
            .terminal_mut()
            .draw(|frame| ui::draw(frame, &mut app))?;
        if app.should_ring {
            session.bell();
            app.should_ring = false;
        }
        if event::poll(Duration::from_millis(250))? {
            match event::read()? {
                Event::Key(key)
                    if matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) =>
                {
                    match app.handle_key(key) {
                        Ok(true) => break,
                        Ok(false) => {}
                        Err(error) => app.message = Some(error.to_string()),
                    }
                }
                Event::Mouse(mouse) => {
                    if let Err(error) = app.handle_mouse(mouse) {
                        app.message = Some(error.to_string());
                    }
                }
                Event::Resize(_, _) | Event::FocusGained | Event::FocusLost | Event::Paste(_) => {}
                Event::Key(_) => {}
            }
        }
        if let Err(error) = app.tick() {
            app.message = Some(error.to_string());
        }
    }
    Ok(())
}
