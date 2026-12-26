use std::error::Error as StdError;

use thiserror::Error;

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

const MAX_RESULTS: usize = 50;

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
