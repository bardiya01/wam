use crate::{cli::Cli, command::handle_command, config::load_config};
use clap::Parser;
use std::error::Error;

mod cli;
mod command;
mod config;
mod files;
mod tui;

fn main() -> Result<(), Box<dyn Error>> {
    let cli = Cli::parse();
    let mut config = load_config(&cli)?;

    if let Some(command) = &cli.command {
        handle_command(command, &mut config, &cli)?;
        return Ok(());
    }

    color_eyre::install()?;
    ratatui::run(|terminal| tui::run(terminal, &mut config, &cli))?;

    Ok(())
}
