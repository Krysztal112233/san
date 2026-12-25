use std::{
    collections::HashSet,
    env,
    ffi::{OsStr, OsString},
    fs, io,
    path::{Path, PathBuf},
};

use gio_unix::prelude::*;
use relm4::gtk::{self, gdk::prelude::*, gio, glib};
use tracing::warn;

pub use crate::error::{ApplicationLaunchError, ApplicationLoadWarning, DesktopFileError};
use crate::{
    error::ActionError,
    list::{ActionId, ActionOutcome, ItemId, ItemKey, ListItem, Provider, ProviderId},
};

const PROVIDER_ID: &str = "applications";
const LAUNCH_ACTION: &str = "launch";

pub struct Application {
    app_info: gio_unix::DesktopAppInfo,
    id: String,
    name: String,
    description: Option<String>,
    icon: gio::Icon,
    search_text: String,
    desktop_path: PathBuf,
}

impl Application {
    fn from_desktop_file(path: &Path) -> Result<Option<Self>, DesktopFileError> {
        let app_info = gio_unix::DesktopAppInfo::from_filename(path)
            .ok_or_else(|| DesktopFileError::new(path))?;
        if !app_info.should_show() {
            return Ok(None);
        }

        let name = app_info.name().to_string();
        let description = app_info
            .description()
            .map(|description| description.to_string())
            .filter(|description| !description.is_empty());
        let icon = app_info
            .icon()
            .unwrap_or_else(|| gio::ThemedIcon::new("application-x-executable").upcast());
        let search_text =
            format!("{} {}", name, description.as_deref().unwrap_or_default()).to_lowercase();

        let id = path
            .file_name()
            .and_then(OsStr::to_str)
            .ok_or_else(|| DesktopFileError::new(path))?
            .to_owned();

        Ok(Some(Self {
            app_info,
            id,
            name,
            description,
            icon,
            search_text,
            desktop_path: path.to_path_buf(),
        }))
    }

    fn id(&self) -> &str {
        &self.id
    }

    fn as_list_item(&self) -> ListItem {
        ListItem {
            key: ItemKey {
                provider: ProviderId::new(PROVIDER_ID),
                item: ItemId::new(self.id()),
            },
            title: self.name.clone(),
            description: self.description.clone(),
            icon: Some(self.icon.clone()),
            action: ActionId::new(LAUNCH_ACTION),
        }
    }

    fn launch(&self) -> Result<(), ApplicationLaunchError> {
        let context = gtk::gdk::Display::default().map(|display| display.app_launch_context());
        self.app_info
            .launch(&[], context.as_ref())
            .map_err(|source| {
                ApplicationLaunchError::new(self.name.clone(), self.desktop_path.clone(), source)
            })
    }
}

pub struct Applications {
    items: Vec<Application>,
    warnings: Vec<ApplicationLoadWarning>,
}

impl Applications {
    pub fn load() -> Self {
        let mut seen = HashSet::new();
        let mut items = Vec::new();
        let mut warnings = Vec::new();

        for directory in application_directories() {
            let entries = match fs::read_dir(&directory) {
                Ok(entries) => entries,
                Err(source) if source.kind() == io::ErrorKind::NotFound => continue,
                Err(source) => {
                    warnings.push(ApplicationLoadWarning::ReadDirectory {
                        path: directory,
                        source,
                    });
                    continue;
                }
            };

            for entry in entries {
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(source) => {
                        warnings.push(ApplicationLoadWarning::ReadEntry {
                            path: directory.clone(),
                            source,
                        });
                        continue;
                    }
                };
                let path = entry.path();
                if path.extension() != Some(OsStr::new("desktop")) {
                    continue;
                }

                match fs::metadata(&path) {
                    Ok(metadata) if metadata.is_file() => {}
                    Ok(_) => continue,
                    Err(source) => {
                        warnings.push(ApplicationLoadWarning::InspectDesktopFile { path, source });
                        continue;
                    }
                }
                if !seen.insert(entry.file_name()) {
                    continue;
                }

                match Application::from_desktop_file(&path) {
                    Ok(Some(application)) => items.push(application),
                    Ok(None) => {}
                    Err(error) => warnings.push(error.into()),
                }
            }
        }

        items.sort_by_cached_key(|application| application.name.to_lowercase());
        Self { items, warnings }
    }

    pub fn warnings(&self) -> &[ApplicationLoadWarning] {
        &self.warnings
    }
}

impl Provider for Applications {
    fn id(&self) -> ProviderId {
        ProviderId::new(PROVIDER_ID)
    }

    fn refresh(&mut self) {
        *self = Self::load();
        for warning in self.warnings() {
            warn!(error = %warning, "application loading warning");
        }
    }

    fn search(&self, query: &str) -> Vec<ListItem> {
        let query = query.trim().to_lowercase();
        self.items
            .iter()
            .filter(|application| matches_query(&application.search_text, &query))
            .map(Application::as_list_item)
            .collect()
    }

    fn activate(&self, item: &ItemId, action: &ActionId) -> Result<ActionOutcome, ActionError> {
        if action.as_str() != LAUNCH_ACTION {
            return Err(ActionError::UnknownAction {
                item: item.as_str().to_owned(),
                action: action.as_str().to_owned(),
            });
        }

        let application = self
            .items
            .iter()
            .find(|application| application.id() == item.as_str())
            .ok_or_else(|| ActionError::UnknownItem {
                item: item.as_str().to_owned(),
            })?;
        application.launch()?;
        Ok(ActionOutcome::Dismiss)
    }
}

/// Add configured paths and bin directories alongside XDG data directories to PATH.
///
/// GDesktopAppInfo rejects desktop files when the program in Exec or TryExec cannot
/// be found through PATH. Minimal session environments, such as systemd services,
/// do not necessarily include the profile bin directories for their XDG data dirs.
/// Configured paths are appended before automatically discovered bin directories.
pub fn prepare_executable_search_path(configured_paths: &[PathBuf]) {
    let Some(path) =
        executable_search_path(env::var_os("PATH"), configured_paths, &data_directories())
    else {
        return;
    };

    // SAFETY: called from main before GTK/GIO initialization and worker threads start.
    unsafe {
        env::set_var("PATH", path);
    }
}

fn executable_search_path(
    existing: Option<OsString>,
    configured_paths: &[PathBuf],
    data_directories: &[PathBuf],
) -> Option<OsString> {
    let mut paths: Vec<PathBuf> = existing
        .as_deref()
        .map(env::split_paths)
        .into_iter()
        .flatten()
        .collect();
    let original_len = paths.len();
    let mut known: HashSet<PathBuf> = paths.iter().cloned().collect();

    for directory in configured_paths
        .iter()
        .filter(|directory| !directory.as_os_str().is_empty())
    {
        if known.insert(directory.clone()) {
            paths.push(directory.clone());
        }
    }

    for bin_directory in data_directories
        .iter()
        .map(|directory| directory.with_file_name("bin"))
        .filter(|directory| directory.is_dir())
    {
        if known.insert(bin_directory.clone()) {
            paths.push(bin_directory);
        }
    }

    if paths.len() == original_len {
        return None;
    }
    env::join_paths(paths).ok()
}

fn data_directories() -> Vec<PathBuf> {
    std::iter::once(glib::user_data_dir())
        .chain(glib::system_data_dirs())
        .filter(|path| !path.as_os_str().is_empty())
        .collect()
}

fn application_directories() -> Vec<PathBuf> {
    data_directories()
        .into_iter()
        .map(|directory| directory.join("applications"))
        .collect()
}

fn matches_query(search_text: &str, query: &str) -> bool {
    query
        .split_whitespace()
        .all(|term| search_text.contains(term))
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use std::os::unix::ffi::OsStringExt;
    use std::{
        env,
        ffi::{OsStr, OsString},
        fs,
        path::PathBuf,
    };

    use super::{Application, executable_search_path, matches_query};

    #[test]
    fn orders_configured_and_automatic_bin_directories() {
        let root = env::temp_dir().join(format!("san-path-test-{}", std::process::id()));
        let data_directory = root.join("share");
        let bin_directory = data_directory.with_file_name("bin");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&bin_directory).unwrap();
        fs::create_dir_all(root.join("without-bin")).unwrap();

        let configured_directory = root.join("configured-bin");
        let path = executable_search_path(
            Some(OsStr::new("/first").to_os_string()),
            std::slice::from_ref(&configured_directory),
            &[
                data_directory.clone(),
                data_directory.clone(),
                root.join("without-bin"),
            ],
        )
        .unwrap();
        let expected = env::join_paths([
            PathBuf::from("/first"),
            configured_directory,
            bin_directory.clone(),
        ])
        .unwrap();
        assert_eq!(path, expected);

        assert!(
            executable_search_path(
                Some(bin_directory.into_os_string()),
                &[],
                std::slice::from_ref(&data_directory),
            )
            .is_none()
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn rejects_non_utf8_desktop_id() {
        let root = env::temp_dir().join(format!("san-desktop-id-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let path = root.join(OsString::from_vec(b"invalid-\xff.desktop".to_vec()));
        fs::write(
            &path,
            "[Desktop Entry]\nName=Invalid ID\nExec=true\nType=Application\n",
        )
        .unwrap();

        assert!(Application::from_desktop_file(&path).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn empty_query_matches_everything() {
        assert!(matches_query("firefox web browser", ""));
    }

    #[test]
    fn every_query_term_must_match() {
        assert!(matches_query("firefox web browser", "fire browser"));
        assert!(!matches_query("firefox web browser", "fire terminal"));
    }
}
