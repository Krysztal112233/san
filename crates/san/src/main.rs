mod app;
mod cli;
mod config;
mod error;
mod query;

use clap::Parser;
use cli::{Cli, Command, has_primary_instance};
use error::AppError;
// Keep `san_plugin_builtins` linked so its distributed provider registrations are retained.
use san_plugin_builtins::prepare_executable_search_path;
use tracing::warn;
use tracing_subscriber::EnvFilter;

fn main() {
    let cli = Cli::parse().validate().unwrap_or_else(|error| error.exit());

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();

    let config = match config::Config::load(cli.config.as_deref()) {
        Ok(config) => config,
        Err(error) => {
            warn!(error = %AppError::from(error), "configuration loading warning");
            config::Config::default()
        }
    };
    config.apply_renderer();
    // SAFETY: GTK/GIO and worker threads have not been initialized yet.
    unsafe {
        prepare_executable_search_path(&config.applications.executable_search_path);
    }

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

    app::run(cli, config.plugins, config.search);
}
