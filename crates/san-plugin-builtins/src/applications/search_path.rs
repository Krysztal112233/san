use std::{collections::HashSet, env, ffi::OsString, path::PathBuf};

use super::data_directories;

/// Add configured paths and bin directories alongside XDG data directories to PATH.
///
/// GDesktopAppInfo rejects desktop files when the program in Exec or TryExec cannot
/// be found through PATH. Minimal session environments, such as systemd services,
/// do not necessarily include the profile bin directories for their XDG data dirs.
/// Configured paths are appended before automatically discovered bin directories.
///
/// # Safety
/// Must be called before GTK/GIO initialization and worker threads start.
pub unsafe fn prepare_executable_search_path(configured_paths: &[PathBuf]) {
    let Some(path) =
        executable_search_path(env::var_os("PATH"), configured_paths, &data_directories())
    else {
        return;
    };

    // SAFETY: upheld by the caller.
    unsafe {
        env::set_var("PATH", path);
    }
}

// GLib uses PATH to validate Exec/TryExec programs in desktop files.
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

#[cfg(test)]
mod tests {
    use std::{env, ffi::OsStr, fs, path::PathBuf};

    use super::executable_search_path;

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
}
