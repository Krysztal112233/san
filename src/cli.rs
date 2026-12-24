use std::path::PathBuf;

use clap::{CommandFactory, Parser, Subcommand};
use relm4::gtk::{gio, glib};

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

pub fn has_primary_instance() -> Result<bool, glib::Error> {
    let connection = gio::bus_get_sync(gio::BusType::Session, None::<&gio::Cancellable>)?;
    let parameters = glib::Variant::from((APPLICATION_ID,));
    let reply = connection.call_sync(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "NameHasOwner",
        Some(&parameters),
        None,
        gio::DBusCallFlags::NONE,
        1_000,
        None::<&gio::Cancellable>,
    )?;
    let (has_owner,) = reply.get::<(bool,)>().ok_or_else(|| {
        glib::Error::new(gio::DBusError::Failed, "unexpected NameHasOwner response")
    })?;
    Ok(has_owner)
}
