use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
};

use figment2::{
    Figment,
    providers::{Format, Toml},
};
use serde::Deserialize;

pub use crate::error::ConfigError;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Renderer {
    #[default]
    Cairo,
    Gl,
    Vulkan,
    Auto,
}

impl Renderer {
    fn gsk_value(self) -> Option<&'static str> {
        match self {
            Self::Cairo => Some("cairo"),
            Self::Gl => Some("gl"),
            Self::Vulkan => Some("vulkan"),
            Self::Auto => None,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub renderer: Renderer,
    pub applications: ApplicationsConfig,
    pub plugins: PluginsConfig,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ApplicationsConfig {
    /// Additional executable search paths, before automatically discovered paths.
    pub executable_search_path: Vec<PathBuf>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PluginsConfig {
    /// Additional plugin search paths, before automatically discovered paths.
    pub search_path: Vec<PathBuf>,
}

pub fn load(explicit_path: Option<&Path>) -> Result<Config, ConfigError> {
    let (path, required) = match explicit_path {
        Some(path) => (path.to_path_buf(), true),
        None => {
            let Some(path) = config_path() else {
                return Ok(Config::default());
            };
            (path, false)
        }
    };

    extract(Figment::from(
        Toml::file(path).search(false).required(required),
    ))
}

pub fn apply_renderer(config: &Config) {
    let existing = env::var_os("GSK_RENDERER");
    let Some(value) = renderer_env_value(config.renderer, existing.as_deref()) else {
        return;
    };

    // SAFETY: called before GTK/GSK initialization and before any worker threads start.
    unsafe {
        env::set_var("GSK_RENDERER", value);
    }
}

fn extract(figment: Figment) -> Result<Config, ConfigError> {
    figment.extract().map_err(ConfigError::from)
}

fn renderer_env_value(
    renderer: Renderer,
    existing: Option<&std::ffi::OsStr>,
) -> Option<&'static str> {
    if existing.is_some_and(|value| !value.is_empty()) {
        return None;
    }
    renderer.gsk_value()
}

fn config_path() -> Option<PathBuf> {
    config_path_from(env::var_os("XDG_CONFIG_HOME"), env::var_os("HOME"))
}

fn config_path_from(xdg_config_home: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    xdg_config_home
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            home.filter(|value| !value.is_empty())
                .map(|home| PathBuf::from(home).join(".config"))
        })
        .map(|directory| directory.join("san").join("config.toml"))
}

#[cfg(test)]
mod tests {
    use super::{
        Config, ConfigError, Renderer, config_path_from, extract, load, renderer_env_value,
    };
    use figment2::{
        Figment,
        providers::{Format, Toml},
    };
    use std::{
        ffi::{OsStr, OsString},
        fs,
        path::PathBuf,
    };

    fn parse_config(contents: &str) -> Result<Config, ConfigError> {
        extract(Figment::from(Toml::string(contents)))
    }

    #[test]
    fn explicit_config_path_is_loaded_and_required() {
        let directory =
            std::env::temp_dir().join(format!("san-config-test-{}", std::process::id()));
        let path = directory.join("config.toml");
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();
        fs::write(&path, "renderer = \"gl\"").unwrap();

        assert_eq!(load(Some(&path)).unwrap().renderer, Renderer::Gl);

        fs::remove_file(&path).unwrap();
        assert!(matches!(load(Some(&path)), Err(ConfigError::Load { .. })));
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn default_renderer_is_cairo() {
        assert_eq!(Config::default().renderer, Renderer::Cairo);
    }

    #[test]
    fn empty_config_uses_defaults() {
        assert_eq!(parse_config("").unwrap().renderer, Renderer::Cairo);
    }

    #[test]
    fn parses_renderer_values() {
        for (value, expected) in [
            ("cairo", Renderer::Cairo),
            ("gl", Renderer::Gl),
            ("vulkan", Renderer::Vulkan),
            ("auto", Renderer::Auto),
        ] {
            let config = parse_config(&format!("renderer = \"{value}\"")).unwrap();
            assert_eq!(config.renderer, expected);
        }
    }

    #[test]
    fn parses_additional_executable_search_paths() {
        let config = parse_config(
            "[applications]\nexecutable_search_path = [\"/nix/store/apps/bin\", \"/opt/bin\"]",
        )
        .unwrap();
        assert_eq!(
            config.applications.executable_search_path,
            [
                PathBuf::from("/nix/store/apps/bin"),
                PathBuf::from("/opt/bin"),
            ]
        );
    }

    #[test]
    fn plugins_config_defaults_to_empty() {
        assert!(parse_config("").unwrap().plugins.search_path.is_empty());
    }

    #[test]
    fn parses_plugin_search_paths() {
        let config =
            parse_config("[plugins]\nsearch_path = [\"/extra/plugins\", \"/opt/plugins\"]")
                .unwrap();
        assert_eq!(
            config.plugins.search_path,
            [
                PathBuf::from("/extra/plugins"),
                PathBuf::from("/opt/plugins")
            ]
        );
    }

    #[test]
    fn rejects_unknown_plugin_field() {
        assert!(matches!(
            parse_config("[plugins]\nunknown = true"),
            Err(ConfigError::Load { .. })
        ));
    }

    #[test]
    fn rejects_invalid_renderer() {
        assert!(matches!(
            parse_config("renderer = \"software\""),
            Err(ConfigError::Load { .. })
        ));
    }

    #[test]
    fn rejects_unknown_fields() {
        assert!(matches!(
            parse_config("renderer = \"gl\"\nunknown = true"),
            Err(ConfigError::Load { .. })
        ));
    }

    #[test]
    fn explicit_environment_overrides_config() {
        assert_eq!(
            renderer_env_value(Renderer::Cairo, Some(OsStr::new("gl"))),
            None
        );
        assert_eq!(renderer_env_value(Renderer::Gl, None), Some("gl"));
        assert_eq!(renderer_env_value(Renderer::Auto, None), None);
        assert_eq!(
            renderer_env_value(Renderer::Cairo, Some(OsStr::new(""))),
            Some("cairo")
        );
    }

    #[test]
    fn config_path_uses_xdg_then_home() {
        assert_eq!(
            config_path_from(
                Some(OsString::from("/tmp/xdg")),
                Some(OsString::from("/home/user")),
            ),
            Some(PathBuf::from("/tmp/xdg/san/config.toml"))
        );
        assert_eq!(
            config_path_from(None, Some(OsString::from("/home/user"))),
            Some(PathBuf::from("/home/user/.config/san/config.toml"))
        );
        assert_eq!(
            config_path_from(Some(OsString::new()), Some(OsString::from("/home/user"))),
            Some(PathBuf::from("/home/user/.config/san/config.toml"))
        );
    }
}
