use san_core::{
    ProviderId, Providers,
    search::{Candidate, Search},
};
use tracing::warn;

use crate::config::{DEFAULT_PROVIDER_TAG, SearchConfig};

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

pub(crate) fn provider_tag(provider: &ProviderId) -> String {
    format!("@{}", provider.as_str())
}

pub struct ProviderChoices {
    providers: Vec<ProviderId>,
    candidates: Vec<Candidate>,
    search: Search,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProviderInputState {
    Default,
    Lookup { completion: Option<String> },
    Invalid { token_len: usize },
    Confirmed { token_len: usize },
}

impl ProviderChoices {
    pub fn new(providers: &Providers) -> Self {
        let providers = providers.provider_ids();
        let candidates = providers
            .iter()
            .map(|provider| {
                Candidate::new(provider.as_str(), provider_tag(provider), provider.as_str())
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

    pub fn input_state(&self, input: &str, selected: Option<&ProviderId>) -> ProviderInputState {
        match QueryInput::parse(input) {
            QueryInput::Home | QueryInput::Default(_) => ProviderInputState::Default,
            QueryInput::ProviderLookup(filter) => {
                if self.is_registered(filter) {
                    ProviderInputState::Confirmed {
                        token_len: 1 + filter.len(),
                    }
                } else {
                    let completion =
                        selected.and_then(|provider| completion_suffix(input, provider));
                    ProviderInputState::Lookup { completion }
                }
            }
            QueryInput::Scoped { provider, .. } => {
                let token_len = 1 + provider.len();
                if self.is_registered(provider) {
                    ProviderInputState::Confirmed { token_len }
                } else {
                    ProviderInputState::Invalid { token_len }
                }
            }
        }
    }

    fn is_registered(&self, id: &str) -> bool {
        self.providers
            .iter()
            .any(|provider| provider.as_str() == id)
    }
}

fn completion_suffix(input: &str, provider: &ProviderId) -> Option<String> {
    let tag = provider_tag(provider);
    if tag.len() <= input.len() || !tag.is_char_boundary(input.len()) {
        return None;
    }
    tag[..input.len()]
        .eq_ignore_ascii_case(input)
        .then(|| tag[input.len()..].to_owned())
}

pub struct SearchDefaults {
    pub default_provider: Option<ProviderId>,
    pub home_provider: Option<ProviderId>,
}

impl SearchDefaults {
    pub fn resolve(config: &SearchConfig, providers: &Providers) -> Self {
        let default_provider = resolve_or_fallback(
            &config.default_tag,
            providers,
            "unknown default search tag; using fallback",
        );
        let home_provider = resolve_or_fallback(
            &config.home_tag,
            providers,
            "invalid or unsupported home tag; using applications home when available",
        );

        Self {
            default_provider,
            home_provider,
        }
    }
}

fn resolve_or_fallback(
    tag: &str,
    providers: &Providers,
    warning: &'static str,
) -> Option<ProviderId> {
    resolve_provider_tag(tag, providers).or_else(|| {
        let fallback = resolve_provider_tag(DEFAULT_PROVIDER_TAG, providers);
        warn!(tag = tag, fallback = ?fallback, "{}", warning);
        fallback
    })
}

fn resolve_provider_tag(tag: &str, providers: &Providers) -> Option<ProviderId> {
    let id = tag.strip_prefix('@').unwrap_or(tag);
    if id.is_empty() || id.chars().any(char::is_whitespace) {
        return None;
    }
    let provider = ProviderId::new(id);
    providers.contains(&provider).then_some(provider)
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
    fn classifies_provider_input_and_completion() {
        let choices = ProviderChoices::new(&providers(&["applications", "windows"]));
        let applications = ProviderId::new("applications");

        assert_eq!(choices.input_state("", None), ProviderInputState::Default);
        assert_eq!(
            choices.input_state("fire", None),
            ProviderInputState::Default
        );
        assert_eq!(
            choices.input_state("@app", Some(&applications)),
            ProviderInputState::Lookup {
                completion: Some("lications".to_owned()),
            }
        );
        assert_eq!(
            choices.input_state("@", Some(&applications)),
            ProviderInputState::Lookup {
                completion: Some("applications".to_owned()),
            }
        );
        assert_eq!(
            choices.input_state("@missing", None),
            ProviderInputState::Lookup { completion: None }
        );
        assert_eq!(
            choices.input_state("@applications", Some(&applications)),
            ProviderInputState::Confirmed {
                token_len: "@applications".len(),
            }
        );
        assert_eq!(
            choices.input_state("@applications fire", Some(&applications)),
            ProviderInputState::Confirmed {
                token_len: "@applications".len(),
            }
        );
        assert_eq!(
            choices.input_state("@unknown fire", None),
            ProviderInputState::Invalid {
                token_len: "@unknown".len(),
            }
        );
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
