use std::{
    io,
    path::{Path, PathBuf},
};

use relm4::gtk::glib;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error(transparent)]
    Config(#[from] ConfigError),

    #[error(transparent)]
    ApplicationLaunch(#[from] ApplicationLaunchError),

    #[error(transparent)]
    PrimaryInstance(#[from] zbus::Error),
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("failed to load configuration: {source}")]
    Load {
        #[source]
        source: Box<figment2::Error>,
    },
}

impl From<figment2::Error> for ConfigError {
    fn from(source: figment2::Error) -> Self {
        Self::Load {
            source: Box::new(source),
        }
    }
}

#[derive(Debug, Error)]
pub enum ApplicationLoadWarning {
    #[error(
        "failed to read application directory {path}: {source}",
        path = .path.display()
    )]
    ReadDirectory {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    #[error(
        "failed to read an entry in application directory {path}: {source}",
        path = .path.display()
    )]
    ReadEntry {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    #[error(
        "failed to inspect desktop file {path}: {source}",
        path = .path.display()
    )]
    InspectDesktopFile {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    #[error(transparent)]
    InvalidDesktopFile(#[from] DesktopFileError),
}

#[derive(Debug, Error)]
#[error("failed to load desktop file {path}", path = .path.display())]
pub struct DesktopFileError {
    path: PathBuf,
}

impl DesktopFileError {
    pub(crate) fn new(path: &Path) -> Self {
        Self {
            path: path.to_path_buf(),
        }
    }
}

#[derive(Debug, Error)]
#[error(
    "failed to launch application `{name}` from {path}: {source}",
    path = .path.display()
)]
pub struct ApplicationLaunchError {
    name: String,
    path: PathBuf,
    #[source]
    source: glib::Error,
}

impl ApplicationLaunchError {
    pub(crate) fn new(name: String, path: PathBuf, source: glib::Error) -> Self {
        Self { name, path, source }
    }

    pub fn glib_error(&self) -> &glib::Error {
        &self.source
    }
}
