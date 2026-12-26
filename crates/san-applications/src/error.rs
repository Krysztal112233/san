use std::{
    io,
    path::{Path, PathBuf},
};

use gio::glib;
use thiserror::Error;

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

    pub fn user_message(&self) -> String {
        format!("无法启动 {}：{}", self.name, self.source)
    }
}
