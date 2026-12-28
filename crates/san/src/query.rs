use san_core::{
    ProviderId, Providers,
    search::{Candidate, Search},
};
use tracing::warn;

use crate::config::SearchConfig;

const DEFAULT_PROVIDER: &str = "@applications";

#[derive(Debug, Eq, PartialEq)]
pub enum QueryInput<'a> {
    Home,
    ProviderLookup(&'a str),
    Scoped { provider: &'a str, query: &'a str },
    Default(&'a str),
}

impl<'a> QueryInput<'a> {
    pub fn parse(input: &'a str) -> Self {
        if input.trim().is_empty() {
            return Self::Home;
        }

        if let Some(rest) = input.strip_prefix('@') {
            return match rest.split_once(' ') {
                Some((provider, query)) => Self::Scoped { provider, query },
                None => Self::ProviderLookup(rest),
            };
        }

        Self::Default(input.trim())
    }
}

pub struct ProviderChoices {
    providers: Vec<ProviderId>,
    candidates: Vec<Candidate>,
    search: Search,
}

impl ProviderChoices {
    pub fn new(providers: &Providers) -> Self {
        let providers = providers.provider_ids();
        let candidates = providers
            .iter()
            .map(|provider| {
                Candidate::new(
                    provider.as_str(),
                    format!("@{}", provider.as_str()),
                    provider.as_str(),
                )
            })
            .collect();
        Self {
            providers,
            candidates,
            search: Search::new(),
        }
    }

    pub fn search(&self, filter: &str) -> Vec<ProviderId> {
        self.search
            .search(filter, self.candidates.iter())
            .into_iter()
            .map(|index| self.providers[index].clone())
            .collect()
    }
}

pub struct SearchDefaults {
    pub default_provider: Option<ProviderId>,
    pub home_provider: Option<ProviderId>,
}

impl SearchDefaults {
    pub fn resolve(config: &SearchConfig, providers: &Providers) -> Self {
        let default_provider = resolve_provider_tag(&config.default_tag, providers).or_else(|| {
            let fallback = resolve_provider_tag(DEFAULT_PROVIDER, providers);
            warn!(
                tag = config.default_tag,
                fallback = ?fallback,
                "unknown default search tag; using fallback"
            );
            fallback
        });
        let home_provider = resolve_provider_tag(&config.home_tag, providers).or_else(|| {
            let fallback = resolve_provider_tag(DEFAULT_PROVIDER, providers);
            warn!(
                tag = config.home_tag,
                fallback = ?fallback,
                "invalid or unsupported home tag; using applications home when available"
            );
            fallback
        });

        Self {
            default_provider,
            home_provider,
        }
    }
}

fn resolve_provider_tag(tag: &str, providers: &Providers) -> Option<ProviderId> {
    let id = tag.strip_prefix('@').unwrap_or(tag);
    if id.is_empty() || id.chars().any(char::is_whitespace) {
        return None;
    }
    let provider = ProviderId::new(id);
    providers
        .provider_ids()
        .into_iter()
        .find(|registered| *registered == provider)
}

#[cfg(test)]
mod tests {
    use san_core::{ActionError, ActionOutcome, ItemId, ListItem, Provider};

    use super::*;
    use crate::config::SearchConfig;

    struct TestProvider(&'static str);

    impl Provider for TestProvider {
        fn id(&self) -> ProviderId {
            ProviderId::new(self.0)
        }

        fn search(&self, _query: &str) -> Vec<ListItem> {
            Vec::new()
        }

        fn activate(
            &self,
            _item: &ItemId,
            _action: &san_core::ActionId,
        ) -> Result<ActionOutcome, ActionError> {
            unreachable!()
        }
    }

    fn providers(ids: &[&'static str]) -> Providers {
        Providers::from_providers(
            ids.iter()
                .map(|id| Box::new(TestProvider(id)) as Box<dyn Provider>)
                .collect(),
        )
    }

    fn search_defaults(default_tag: &str, home_tag: &str) -> SearchDefaults {
        SearchDefaults::resolve(
            &SearchConfig {
                default_tag: default_tag.to_owned(),
                home_tag: home_tag.to_owned(),
            },
            &providers(&["applications", "windows"]),
        )
    }

    #[test]
    fn parses_empty_and_default_queries() {
        assert_eq!(QueryInput::parse(""), QueryInput::Home);
        assert_eq!(QueryInput::parse(" \t "), QueryInput::Home);
        assert_eq!(QueryInput::parse("fire"), QueryInput::Default("fire"));
        assert_eq!(
            QueryInput::parse(" mail @app "),
            QueryInput::Default("mail @app")
        );
    }

    #[test]
    fn parses_provider_lookup_and_scoped_queries() {
        assert_eq!(QueryInput::parse("@"), QueryInput::ProviderLookup(""));
        assert_eq!(QueryInput::parse("@app"), QueryInput::ProviderLookup("app"));
        assert_eq!(
            QueryInput::parse("@windows"),
            QueryInput::ProviderLookup("windows")
        );
        assert_eq!(
            QueryInput::parse("@app fire"),
            QueryInput::Scoped {
                provider: "app",
                query: "fire",
            }
        );
        assert_eq!(
            QueryInput::parse("@applications "),
            QueryInput::Scoped {
                provider: "applications",
                query: "",
            }
        );
        assert_eq!(
            QueryInput::parse("@applications fire"),
            QueryInput::Scoped {
                provider: "applications",
                query: "fire",
            }
        );
        assert_eq!(
            QueryInput::parse("@applications  fire"),
            QueryInput::Scoped {
                provider: "applications",
                query: " fire",
            }
        );
    }

    #[test]
    fn provider_choices_fuzzily_search_registered_tags() {
        let choices = ProviderChoices::new(&providers(&["applications", "windows"]));
        let ids = |filter| {
            choices
                .search(filter)
                .into_iter()
                .map(|provider| provider.as_str().to_owned())
                .collect::<Vec<_>>()
        };

        assert_eq!(ids("app"), ["applications"]);
        assert_eq!(ids("w"), ["windows"]);
        assert_eq!(ids(""), ["applications", "windows"]);
        assert!(ids("missing").is_empty());
    }

    #[test]
    fn resolves_configured_provider_tags_with_applications_fallback() {
        let defaults = search_defaults("@windows", "@windows");
        assert_eq!(
            defaults.default_provider.as_ref().map(ProviderId::as_str),
            Some("windows")
        );
        assert_eq!(
            defaults.home_provider.as_ref().map(ProviderId::as_str),
            Some("windows")
        );

        let fallbacks = search_defaults("@missing", "@missing");
        assert_eq!(
            fallbacks.default_provider.as_ref().map(ProviderId::as_str),
            Some("applications")
        );
        assert_eq!(
            fallbacks.home_provider.as_ref().map(ProviderId::as_str),
            Some("applications")
        );

        let windows_only = providers(&["windows"]);
        let missing = SearchDefaults::resolve(
            &SearchConfig {
                default_tag: "@missing".to_owned(),
                home_tag: "@missing".to_owned(),
            },
            &windows_only,
        );
        assert!(missing.default_provider.is_none());
        assert!(missing.home_provider.is_none());
    }
}
