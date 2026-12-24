mod app;
mod applications;
mod cli;

use applications::Applications;
use clap::{CommandFactory, Parser};
use cli::{Cli, Command, has_primary_instance};
use tracing::warn;
use tracing_subscriber::EnvFilter;

const DEFAULT_GSK_RENDERER: &str = "cairo";

fn configure_renderer_default() {
    if std::env::var_os("GSK_RENDERER").is_none_or(|value| value.is_empty()) {
        // SAFETY: called at the start of main, before GTK/GSK initialization or any threads.
        unsafe {
            std::env::set_var("GSK_RENDERER", DEFAULT_GSK_RENDERER);
        }
    }
}

fn main() {
    configure_renderer_default();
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

    if matches!(cli.command, Some(Command::Close)) {
        match has_primary_instance() {
            Ok(false) => return,
            Ok(true) => {}
            Err(error) => {
                warn!(error = %error, "failed to query running launcher instance");
            }
        }
    }

    let applications = Applications::load();
    for warning in applications.warnings() {
        warn!(error = %warning, "application loading warning");
    }
    app::run(applications, cli);
}
