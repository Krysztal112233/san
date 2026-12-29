mod error;
mod search_path;

use std::{
    collections::HashSet,
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
};

use gdk4::prelude::*;
use gio::glib;
use san_core::{
    ActionError, ActionId, ActionOutcome, ItemId, ItemKey, ListItem, MAX_RESULTS, Provider,
    ProviderId, ProviderManifest,
    search::{Candidate, Search},
};
use tracing::warn;

pub use self::error::{ApplicationLaunchError, ApplicationLoadWarning, DesktopFileError};
pub use search_path::prepare_executable_search_path;

const PROVIDER_ID: &str = "applications";
const LAUNCH_ACTION: &str = "launch";

pub struct Application {
    app_info: gio_unix::DesktopAppInfo,
    id: String,
    name: String,
    description: Option<String>,
    icon: gio::Icon,
    candidate: Candidate,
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
        let id = path
            .file_name()
            .and_then(OsStr::to_str)
            .ok_or_else(|| DesktopFileError::new(path))?
            .to_owned();

        let candidate = Candidate::new(
            id.clone(),
            name.clone(),
            format!("{} {}", name, description.as_deref().unwrap_or_default()),
        );

        Ok(Some(Self {
            app_info,
            id,
            name,
            description,
            icon,
            candidate,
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
        let context = gdk4::Display::default().map(|display| display.app_launch_context());
        self.app_info
            .launch(&[], context.as_ref())
            .map_err(|source| {
                ApplicationLaunchError::new(self.name.clone(), self.desktop_path.clone(), source)
            })
    }
}

pub struct Applications {
    items: Vec<Application>,
    search: Search,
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

        for warning in warnings {
            warn!(error = %warning, "application loading warning");
        }
        Self {
            items,
            search: Search::new(),
        }
    }
}

impl Provider for Applications {
    fn manifest(&self) -> ProviderManifest {
        ProviderManifest {
            id: ProviderId::new(PROVIDER_ID),
            name: "Applications".to_owned(),
            icon: gio::ThemedIcon::new("application-x-executable").upcast(),
        }
    }

    fn refresh(&mut self) {
        *self = Self::load();
    }

    fn search(&self, query: &str) -> Vec<ListItem> {
        self.search
            .search_top(
                query,
                self.items.iter().map(|application| &application.candidate),
                MAX_RESULTS,
            )
            .into_iter()
            .map(|index| self.items[index].as_list_item())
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
        application.launch().map_err(ActionError::provider)?;
        Ok(ActionOutcome::Dismiss)
    }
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

#[cfg(test)]
mod tests {
    use std::{env, fs, path::PathBuf};
    #[cfg(unix)]
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};

    use san_core::{ListItem, Provider, search::Search};

    use super::{Application, Applications};

    fn test_root(name: &str) -> PathBuf {
        env::temp_dir().join(format!("san-applications-{name}-{}", std::process::id()))
    }

    fn applications(test_name: &str, entries: &[(&str, &str, &str)]) -> Applications {
        let root = test_root(test_name);
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();

        let items: Vec<_> = entries
            .iter()
            .map(|(id, name, description)| {
                let path = root.join(id);
                fs::write(
                    &path,
                    format!(
                        "[Desktop Entry]\nType=Application\nName={name}\nComment={description}\nExec=true\n"
                    ),
                )
                .unwrap();
                Application::from_desktop_file(&path).unwrap().unwrap()
            })
            .collect();
        fs::remove_dir_all(root).unwrap();

        Applications {
            items,
            search: Search::new(),
        }
    }

    fn titles(results: &[ListItem]) -> Vec<&str> {
        results.iter().map(|item| item.title.as_str()).collect()
    }

    #[cfg(unix)]
    #[test]
    fn rejects_non_utf8_desktop_id() {
        let root = test_root("non-utf8-id");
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
    fn search_maps_ranked_candidates_to_list_items() {
        let applications = applications(
            "ranking",
            &[
                ("fuzzy.desktop", "File Index Remote Executor", "Tools"),
                ("firefox.desktop", "Firefox", "Web Browser"),
            ],
        );

        let results = applications.search("fire");
        assert_eq!(titles(&results), ["Firefox", "File Index Remote Executor"]);
        assert_eq!(results[0].key.provider.as_str(), "applications");
        assert_eq!(results[0].key.item.as_str(), "firefox.desktop");
        assert_eq!(results[0].action.as_str(), "launch");
    }

    #[test]
    fn empty_search_lists_applications_deterministically() {
        let applications = applications(
            "empty-search",
            &[
                ("zeta.desktop", "Zeta", "Last"),
                ("alpha.desktop", "Alpha", "First"),
            ],
        );

        assert_eq!(titles(&applications.search("")), ["Alpha", "Zeta"]);
    }

    #[test]
    fn search_uses_localized_desktop_name() {
        let applications = applications(
            "chinese",
            &[
                ("firefox.desktop", "火狐浏览器", "网络浏览器"),
                ("files.desktop", "文件管理器", "文件"),
            ],
        );

        assert_eq!(titles(&applications.search("火浏")), ["火狐浏览器"]);
    }
}
