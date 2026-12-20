use std::io;

use crossterm::event::{self, Event, KeyEventKind};
use ratatui::DefaultTerminal;

use crate::{cli::Cli, config::Config};

use self::{app::App, ui::render};

mod app;
mod ui;

pub fn run(terminal: &mut DefaultTerminal, config: &mut Config, cli: &Cli) -> io::Result<()> {
    let mut app = App::new(config, cli);

    while !app.should_quit {
        terminal.draw(|frame| render(frame, &mut app))?;

        if let Event::Key(key) = event::read()?
            && key.kind == KeyEventKind::Press
        {
            app.handle_key(key);
        }
    }

    Ok(())
}
