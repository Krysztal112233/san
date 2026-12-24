mod app;
mod applications;
mod cli;
mod config;
mod error;

use applications::{Applications, prepare_executable_search_path};
use clap::{CommandFactory, Parser};
use cli::{Cli, Command, has_primary_instance};
use error::AppError;
use tracing::warn;
use tracing_subscriber::EnvFilter;

fn main() {
    let cli = Cli::parse().validate().unwrap_or_else(|error| error.exit());
    if cli.command.is_none() && !cli.daemon {
        let mut command = Cli::command();
        command.print_help().unwrap();
        println!();
        return;
    }

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();

    let config = match config::load(cli.config.as_deref()) {
        Ok(config) => config,
        Err(error) => {
            warn!(error = %AppError::from(error), "configuration loading warning");
            config::Config::default()
        }
    };
    config::apply_renderer(&config);
    prepare_executable_search_path(&config.applications.executable_search_path);

    if matches!(cli.command, Some(Command::Close)) {
        match has_primary_instance() {
            Ok(false) => return,
            Ok(true) => {}
            Err(error) => {
                warn!(
                    error = %AppError::from(error),
                    "failed to query running launcher instance"
                );
            }
        }
    }

    let applications = Applications::load();
    for warning in applications.warnings() {
        warn!(error = %warning, "application loading warning");
    }
    app::run(applications, cli);
}
