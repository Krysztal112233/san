use san_core::ActionError;
use san_plugin_builtins::ApplicationLaunchError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error(transparent)]
    Config(#[from] ConfigError),

    #[error(transparent)]
    PrimaryInstance(#[from] zbus::Error),

    #[error(transparent)]
    Action(#[from] ActionError),
}

pub fn action_user_message(error: &ActionError) -> String {
    if let ActionError::Provider(source) = error
        && let Some(error) = source.downcast_ref::<ApplicationLaunchError>()
    {
        return error.user_message();
    }
    error.to_string()
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("failed to load configuration: {source}")]
    Load {
        #[source]
        source: Box<figment2::Error>,
    },
}

impl From<figment2::Error> for ConfigError {
    fn from(source: figment2::Error) -> Self {
        Self::Load {
            source: Box::new(source),
        }
    }
}
