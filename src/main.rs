mod app;
mod applications;

use applications::Applications;
use tracing::warn;
use tracing_subscriber::EnvFilter;

fn main() {
    let daemon = std::env::args().any(|argument| argument == "--daemon");
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();

    let applications = Applications::load();
    for warning in applications.warnings() {
        warn!(error = %warning, "application loading warning");
    }
    app::run(applications, daemon);
}
