// SPDX-License-Identifier: LicenseRef-MITNC-1.0
// Copyright (c) 2026 Zhao Boqiang

mod app;
mod cleaner;
mod env;
mod registry;
mod scan;
mod ui;
mod util;

use std::io;

use crossterm::event::{self, Event, KeyEventKind};
use ratatui::DefaultTerminal;

fn main() -> io::Result<()> {
    let original_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        ratatui::restore();
        original_hook(info);
    }));
    let mut terminal = ratatui::try_init()?;
    let result = run(&mut terminal);
    ratatui::restore();
    result
}

fn run(terminal: &mut DefaultTerminal) -> io::Result<()> {
    let mut app = app::App::new(registry::registry(), env::Env::from_env());
    loop {
        terminal.draw(|f| ui::draw(f, &app))?;
        if event::poll(app::TICK)?
            && let Event::Key(key) = event::read()?
            && key.kind == KeyEventKind::Press
            && app.handle_key(key)
        {
            break;
        }
        app.drain_msgs();
        app.tick();
    }
    Ok(())
}
