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

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{Cli, Command};
    use clap::{CommandFactory, Parser};

    #[test]
    fn bare_invocation_displays_help() {
        let error = Cli::try_parse_from(["san"]).unwrap_err();
        assert_eq!(
            error.kind(),
            clap::error::ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
        );
        assert_eq!(error.exit_code(), 2);
    }

    #[test]
    fn daemon_flag_is_parsed() {
        assert!(Cli::try_parse_from(["san", "--daemon"]).unwrap().daemon);
    }

    #[test]
    fn config_path_is_parsed() {
        let cli = Cli::try_parse_from([
            "san",
            "--daemon",
            "--config",
            "/nix/store/example-san-config.toml",
        ])
        .unwrap();
        assert_eq!(
            cli.config,
            Some(PathBuf::from("/nix/store/example-san-config.toml"))
        );

        let cli = Cli::try_parse_from(["san", "open", "--config", "relative.toml"]).unwrap();
        assert_eq!(cli.config, Some(PathBuf::from("relative.toml")));
    }

    #[test]
    fn window_commands_are_parsed() {
        for (name, expected) in [
            ("toggle", Command::Toggle),
            ("open", Command::Open),
            ("close", Command::Close),
        ] {
            let cli = Cli::try_parse_from(["san", name]).unwrap();
            assert_eq!(cli.command, Some(expected));
        }
    }

    #[test]
    fn daemon_conflicts_with_window_commands() {
        let cli = Cli::try_parse_from(["san", "--daemon", "open"]).unwrap();
        assert!(cli.validate().is_err());
    }

    #[test]
    fn help_lists_window_commands() {
        let help = Cli::command().render_help().to_string();
        for command in ["toggle", "open", "close"] {
            assert!(help.contains(command));
        }
        assert!(help.contains("--config"));
    }
}
