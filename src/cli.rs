use std::{path::PathBuf, time::Duration};

use clap::{CommandFactory, Parser, Subcommand};

pub const APPLICATION_ID: &str = "dev.krysztal.san";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Subcommand)]
pub enum Command {
    Toggle,
    Open,
    Close,
}

#[derive(Debug, Parser)]
#[command(
    name = "san",
    version,
    about = "A Wayland application launcher",
    arg_required_else_help = true
)]
pub struct Cli {
    /// Preload the launcher and keep it resident
    #[arg(long)]
    pub daemon: bool,

    /// Read configuration from PATH when starting the launcher
    #[arg(long, value_name = "PATH", global = true)]
    pub config: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Option<Command>,
}

impl Cli {
    pub fn validate(self) -> Result<Self, clap::Error> {
        if self.daemon && self.command.is_some() {
            Err(Cli::command().error(
                clap::error::ErrorKind::ArgumentConflict,
                "--daemon cannot be used with a subcommand",
            ))
        } else {
            Ok(self)
        }
    }
}

pub fn has_primary_instance() -> Result<bool, zbus::Error> {
    zbus::block_on(async {
        let connection = zbus::connection::Builder::session()
            .method_timeout(Duration::from_secs(1))
            .build()
            .await?;
        let proxy = zbus::fdo::DBusProxy::new(&connection).await?;
        let has_owner = proxy
            .name_has_owner(zbus::names::BusName::from_static_str(APPLICATION_ID)?)
            .await?;

        Ok(has_owner)
    })
}
