pub mod search;

use std::error::Error as StdError;

use thiserror::Error;
use tracing::{debug, warn};

#[derive(Debug, Error)]
pub enum ActionError {
    #[error("unknown provider `{provider}`")]
    UnknownProvider { provider: String },

    #[error("unknown item `{item}`")]
    UnknownItem { item: String },

    #[error("unknown action `{action}` for item `{item}`")]
    UnknownAction { item: String, action: String },

    #[error(transparent)]
    Provider(#[from] Box<dyn StdError + Send + Sync>),
}

impl ActionError {
    pub fn provider(error: impl StdError + Send + Sync + 'static) -> Self {
        Self::Provider(Box::new(error))
    }
}

pub const MAX_RESULTS: usize = 50;

pub type ProviderFactory = fn() -> Box<dyn Provider>;

#[linkme::distributed_slice]
pub static BUILTIN_PROVIDERS: [fn() -> Box<dyn Provider>];

pub fn builtin_providers() -> Vec<Box<dyn Provider>> {
    BUILTIN_PROVIDERS
        .iter()
        .map(|factory| (*factory)())
        .collect()
}

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct ProviderId(String);

impl ProviderId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct ItemId(String);

impl ItemId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct ActionId(String);

impl ActionId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct ItemKey {
    pub provider: ProviderId,
    pub item: ItemId,
}

#[derive(Clone, Debug)]
pub struct ListItem {
    pub key: ItemKey,
    pub title: String,
    pub description: Option<String>,
    pub icon: Option<gio::Icon>,
    pub action: ActionId,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ActionOutcome {
    Dismiss,
}

pub trait Provider {
    fn id(&self) -> ProviderId;
    fn refresh(&mut self) {}
    fn search(&self, query: &str) -> Vec<ListItem>;
    fn activate(&self, item: &ItemId, action: &ActionId) -> Result<ActionOutcome, ActionError>;
}

pub struct Providers {
    providers: Vec<Box<dyn Provider>>,
}

impl Providers {
    pub fn new(provider: impl Provider + 'static) -> Self {
        Self {
            providers: vec![Box::new(provider)],
        }
    }

    pub fn from_providers(mut providers: Vec<Box<dyn Provider>>) -> Self {
        providers.sort_by_cached_key(|provider| provider.id().as_str().to_owned());

        let mut retained = Vec::with_capacity(providers.len());
        let mut providers = providers.into_iter().peekable();
        while let Some(provider) = providers.next() {
            let id = provider.id();
            let mut count = 1usize;
            while providers
                .peek()
                .is_some_and(|next| next.id().as_str() == id.as_str())
            {
                providers.next();
                count += 1;
            }

            if count > 1 {
                warn!(
                    provider = id.as_str(),
                    count, "duplicate provider id; dropping all providers with this id"
                );
                continue;
            }
            retained.push(provider);
        }

        debug!(
            providers = ?retained
                .iter()
                .map(|provider| provider.id().as_str().to_owned())
                .collect::<Vec<_>>(),
            "registered providers"
        );
        Self {
            providers: retained,
        }
    }

    pub fn refresh(&mut self) {
        for provider in &mut self.providers {
            provider.refresh();
        }
    }

    pub fn search(&self, query: &str) -> Vec<ListItem> {
        self.providers
            .iter()
            .flat_map(|provider| provider.search(query))
            .take(MAX_RESULTS)
            .collect()
    }

    pub fn activate(&self, key: &ItemKey, action: &ActionId) -> Result<ActionOutcome, ActionError> {
        let provider = self
            .providers
            .iter()
            .find(|provider| provider.id() == key.provider)
            .ok_or_else(|| ActionError::UnknownProvider {
                provider: key.provider.as_str().to_owned(),
            })?;
        provider.activate(&key.item, action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestProvider {
        id: String,
        items: Vec<ListItem>,
    }

    impl TestProvider {
        fn named(id: &str) -> Self {
            Self {
                id: id.to_owned(),
                items: vec![test_item(id, 0)],
            }
        }

        fn with_item_count(id: &str, count: usize) -> Self {
            Self {
                id: id.to_owned(),
                items: (0..count).map(|index| test_item(id, index)).collect(),
            }
        }
    }

    impl Provider for TestProvider {
        fn id(&self) -> ProviderId {
            ProviderId::new(self.id.clone())
        }

        fn search(&self, _query: &str) -> Vec<ListItem> {
            self.items.clone()
        }

        fn activate(
            &self,
            _item: &ItemId,
            action: &ActionId,
        ) -> Result<ActionOutcome, ActionError> {
            if action.as_str() == "ok" {
                Ok(ActionOutcome::Dismiss)
            } else {
                Err(ActionError::UnknownAction {
                    item: "item".to_owned(),
                    action: action.as_str().to_owned(),
                })
            }
        }
    }

    fn test_item(provider: &str, index: usize) -> ListItem {
        ListItem {
            key: ItemKey {
                provider: ProviderId::new(provider),
                item: ItemId::new(index.to_string()),
            },
            title: format!("Item {index}"),
            description: None,
            icon: None,
            action: ActionId::new("ok"),
        }
    }

    fn ids(providers: &Providers) -> Vec<String> {
        providers
            .providers
            .iter()
            .map(|provider| provider.id().as_str().to_owned())
            .collect()
    }

    #[test]
    fn from_providers_sorts_and_drops_duplicate_ids() {
        let providers: Vec<Box<dyn Provider>> = vec![
            Box::new(TestProvider::named("zeta")),
            Box::new(TestProvider::named("dup")),
            Box::new(TestProvider::named("alpha")),
            Box::new(TestProvider::named("dup")),
            Box::new(TestProvider::named("beta")),
        ];

        let registry = Providers::from_providers(providers);

        assert_eq!(ids(&registry), ["alpha", "beta", "zeta"]);
    }

    #[test]
    fn new_keeps_single_provider() {
        let registry = Providers::new(TestProvider::named("only"));

        assert_eq!(ids(&registry), ["only"]);
        assert_eq!(registry.search("query").len(), 1);
    }

    #[test]
    fn search_truncates_to_max_results() {
        let registry = Providers::new(TestProvider::with_item_count("many", MAX_RESULTS + 10));

        assert_eq!(registry.search("query").len(), MAX_RESULTS);
    }

    #[test]
    fn activate_routes_by_provider_id() {
        let registry = Providers::new(TestProvider::named("app"));
        let key = ItemKey {
            provider: ProviderId::new("app"),
            item: ItemId::new("item"),
        };

        assert!(matches!(
            registry.activate(&key, &ActionId::new("ok")),
            Ok(ActionOutcome::Dismiss)
        ));

        let unknown = ItemKey {
            provider: ProviderId::new("missing"),
            item: ItemId::new("item"),
        };
        assert!(matches!(
            registry.activate(&unknown, &ActionId::new("ok")),
            Err(ActionError::UnknownProvider { provider }) if provider == "missing"
        ));
    }

    #[test]
    fn builtin_providers_is_empty_without_registered_factories() {
        assert!(builtin_providers().is_empty());
    }
}
