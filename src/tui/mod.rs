use std::io;

use crossterm::event::{self, Event, KeyEventKind};
use ratatui::DefaultTerminal;
use ratatui_image::picker::Picker;

use crate::{cli::Cli, config::Config};

use self::{app::App, ui::render};

mod app;
mod ui;

pub fn run(terminal: &mut DefaultTerminal, config: &mut Config, cli: &Cli) -> io::Result<()> {
    let picker = Picker::from_query_stdio().unwrap_or_else(|_| Picker::halfblocks());
    let mut app = App::new(config, cli, picker);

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
