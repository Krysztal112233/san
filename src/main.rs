mod app;
mod applications;

use applications::Applications;
use clap::Parser;
use tracing::warn;
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(name = "san", version, about = "A Wayland application launcher")]
struct Cli {
    /// Preload the launcher and keep it resident
    #[arg(long)]
    daemon: bool,
}

fn main() {
    let cli = Cli::parse();
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();

    let applications = Applications::load();
    for warning in applications.warnings() {
        warn!(error = %warning, "application loading warning");
    }
    app::run(applications, cli.daemon);
}

#[cfg(test)]
mod tests {
    use super::Cli;
    use clap::Parser;

    #[test]
    fn daemon_flag_is_parsed() {
        assert!(Cli::try_parse_from(["san", "--daemon"]).unwrap().daemon);
    }

    #[test]
    fn launcher_is_ephemeral_by_default() {
        assert!(!Cli::try_parse_from(["san"]).unwrap().daemon);
    }
}
