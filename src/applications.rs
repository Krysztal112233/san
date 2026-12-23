use std::{
    collections::HashSet,
    env, fs,
    path::{Path, PathBuf},
};

use gio_unix::prelude::*;
use relm4::gtk::{self, gdk::prelude::*, gio};

const MAX_RESULTS: usize = 50;

#[derive(Clone)]
pub struct Application {
    app_info: gio_unix::DesktopAppInfo,
    pub name: String,
    pub description: Option<String>,
    pub icon: gio::Icon,
    search_text: String,
}

impl Application {
    fn from_desktop_file(path: &Path) -> Option<Self> {
        let app_info = gio_unix::DesktopAppInfo::from_filename(path)?;
        if !app_info.should_show() {
            return None;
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

        Some(Self {
            app_info,
            name,
            description,
            icon,
            search_text,
        })
    }

    pub fn launch(&self) -> Result<(), gtk::glib::Error> {
        let context = gtk::gdk::Display::default().map(|display| display.app_launch_context());
        self.app_info.launch(&[], context.as_ref())
    }
}

pub struct Applications {
    items: Vec<Application>,
}

impl Applications {
    pub fn load() -> Self {
        let mut seen = HashSet::new();
        let mut items = application_directories()
            .into_iter()
            .filter_map(|directory| fs::read_dir(directory).ok())
            .flatten()
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_file())
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "desktop")
            })
            .filter(|path| {
                path.file_name()
                    .is_some_and(|name| seen.insert(name.to_os_string()))
            })
            .filter_map(|path| Application::from_desktop_file(&path))
            .collect::<Vec<_>>();

        items.sort_by_cached_key(|application| application.name.to_lowercase());
        Self { items }
    }

    pub fn search(&self, query: &str) -> Vec<usize> {
        let query = query.trim().to_lowercase();
        self.items
            .iter()
            .enumerate()
            .filter(|(_, application)| matches_query(&application.search_text, &query))
            .take(MAX_RESULTS)
            .map(|(index, _)| index)
            .collect()
    }

    pub fn get(&self, index: usize) -> Option<&Application> {
        self.items.get(index)
    }
}

fn application_directories() -> Vec<PathBuf> {
    let user_data_dir = env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| {
        env::var_os("HOME")
            .map(PathBuf::from)
            .map(|home| home.join(".local/share"))
    });
    let system_data_dirs = env::var_os("XDG_DATA_DIRS")
        .map(|directories| env::split_paths(&directories).collect())
        .unwrap_or_else(|| {
            vec![
                PathBuf::from("/usr/local/share"),
                PathBuf::from("/usr/share"),
            ]
        });

    user_data_dir
        .into_iter()
        .chain(system_data_dirs)
        .filter(|path| !path.as_os_str().is_empty())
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
    use super::matches_query;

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
