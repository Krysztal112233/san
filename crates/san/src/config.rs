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

pub(crate) const DEFAULT_PROVIDER_TAG: &str = "@applications";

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

    fn env_value(self, existing: Option<&std::ffi::OsStr>) -> Option<&'static str> {
        if existing.is_some_and(|value| !value.is_empty()) {
            return None;
        }
        self.gsk_value()
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub renderer: Renderer,
    pub applications: ApplicationsConfig,
    pub plugins: PluginsConfig,
    pub search: SearchConfig,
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

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SearchConfig {
    /// Provider tag used for non-empty input without an explicit tag.
    pub default_tag: String,
    /// Provider shown for completely empty input.
    pub home_tag: String,
}

impl Default for SearchConfig {
    fn default() -> Self {
        Self {
            default_tag: DEFAULT_PROVIDER_TAG.to_owned(),
            home_tag: DEFAULT_PROVIDER_TAG.to_owned(),
        }
    }
}

impl Config {
    pub fn load(explicit_path: Option<&Path>) -> Result<Self, ConfigError> {
        let (path, required) = match explicit_path {
            Some(path) => (path.to_path_buf(), true),
            None => {
                let Some(path) = Self::path() else {
                    return Ok(Self::default());
                };
                (path, false)
            }
        };

        Self::from_figment(Figment::from(
            Toml::file(path).search(false).required(required),
        ))
    }

    pub fn apply_renderer(&self) {
        let existing = env::var_os("GSK_RENDERER");
        let Some(value) = self.renderer.env_value(existing.as_deref()) else {
            return;
        };

        // SAFETY: called before GTK/GSK initialization and before any worker threads start.
        unsafe {
            env::set_var("GSK_RENDERER", value);
        }
    }

    fn from_figment(figment: Figment) -> Result<Self, ConfigError> {
        figment.extract().map_err(ConfigError::from)
    }

    fn path() -> Option<PathBuf> {
        Self::path_from(env::var_os("XDG_CONFIG_HOME"), env::var_os("HOME"))
    }

    fn path_from(xdg_config_home: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
        xdg_config_home
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                home.filter(|value| !value.is_empty())
                    .map(|home| PathBuf::from(home).join(".config"))
            })
            .map(|directory| directory.join("san").join("config.toml"))
    }
}

#[cfg(test)]
mod tests {
    use super::{Config, ConfigError, Renderer};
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
        Config::from_figment(Figment::from(Toml::string(contents)))
    }

    #[test]
    fn explicit_config_path_is_loaded_and_required() {
        let directory =
            std::env::temp_dir().join(format!("san-config-test-{}", std::process::id()));
        let path = directory.join("config.toml");
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();
        fs::write(&path, "renderer = \"gl\"").unwrap();

        assert_eq!(Config::load(Some(&path)).unwrap().renderer, Renderer::Gl);

        fs::remove_file(&path).unwrap();
        assert!(matches!(
            Config::load(Some(&path)),
            Err(ConfigError::Load { .. })
        ));
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn empty_config_uses_defaults() {
        let config = parse_config("").unwrap();
        assert_eq!(config.renderer, Renderer::Cairo);
        assert!(config.applications.executable_search_path.is_empty());
        assert!(config.plugins.search_path.is_empty());
        assert_eq!(config.search.default_tag, "@applications");
        assert_eq!(config.search.home_tag, "@applications");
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
    fn parses_search_tags() {
        let config =
            parse_config("[search]\ndefault_tag = \"@windows\"\nhome_tag = \"@applications\"")
                .unwrap();
        assert_eq!(config.search.default_tag, "@windows");
        assert_eq!(config.search.home_tag, "@applications");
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
    fn rejects_invalid_renderer() {
        assert!(matches!(
            parse_config("renderer = \"software\""),
            Err(ConfigError::Load { .. })
        ));
    }

    #[test]
    fn rejects_unknown_fields() {
        let cases = [
            ("root", "renderer = \"gl\"\nunknown = true"),
            ("applications", "[applications]\nunknown = true"),
            ("plugins", "[plugins]\nunknown = true"),
            ("search", "[search]\nunknown = true"),
        ];

        for (section, contents) in cases {
            assert!(
                matches!(parse_config(contents), Err(ConfigError::Load { .. })),
                "expected {section} unknown field to be rejected"
            );
        }
    }

    #[test]
    fn explicit_environment_overrides_config() {
        assert_eq!(Renderer::Cairo.env_value(Some(OsStr::new("gl"))), None);
        assert_eq!(Renderer::Gl.env_value(None), Some("gl"));
        assert_eq!(Renderer::Auto.env_value(None), None);
        assert_eq!(
            Renderer::Cairo.env_value(Some(OsStr::new(""))),
            Some("cairo")
        );
    }

    #[test]
    fn config_path_uses_xdg_then_home() {
        assert_eq!(
            Config::path_from(
                Some(OsString::from("/tmp/xdg")),
                Some(OsString::from("/home/user")),
            ),
            Some(PathBuf::from("/tmp/xdg/san/config.toml"))
        );
        assert_eq!(
            Config::path_from(None, Some(OsString::from("/home/user"))),
            Some(PathBuf::from("/home/user/.config/san/config.toml"))
        );
        assert_eq!(
            Config::path_from(Some(OsString::new()), Some(OsString::from("/home/user"))),
            Some(PathBuf::from("/home/user/.config/san/config.toml"))
        );
    }
}
