//! AI Provider Registry
//!
//! Central registry for managing AI providers with support for
//! dynamic registration, health checks, and default provider selection.

use std::collections::HashMap;
use std::env;
use std::sync::Arc;
use tokio::sync::RwLock;

use crate::{AIProvider, MockProvider, ProviderError};

/// Provider registry for managing multiple AI providers
#[derive(Default)]
pub struct ProviderRegistry {
    state: RwLock<State>,
}

#[derive(Default)]
struct State {
    by_name: HashMap<String, Arc<dyn AIProvider>>,
    default_provider: Option<String>,
}

impl ProviderRegistry {
    /// Create a new empty registry
    pub fn new() -> Self {
        Self::default()
    }

    /// Create and configure registry from environment variables
    ///
    /// Environment variables:
    /// - `NEXIS_DEFAULT_PROVIDER`: Default provider name (openai/anthropic/mock)
    /// - `OPENAI_API_KEY`: OpenAI API key
    /// - `ANTHROPIC_API_KEY`: Anthropic API key
    ///
    /// At least one API key must be provided for non-mock providers.
    pub fn from_env() -> Self {
        let mut state = State::default();

        if let Ok(api_key) = env::var("OPENAI_API_KEY") {
            let provider = crate::providers::OpenAIProvider::new(
                api_key,
                env::var("OPENAI_API_BASE")
                    .unwrap_or_else(|_| "https://api.openai.com/v1".to_string()),
                env::var("OPENAI_DEFAULT_MODEL").unwrap_or_else(|_| "gpt-4o-mini".to_string()),
            );
            state
                .by_name
                .insert("openai".to_string(), Arc::new(provider));
        }

        if let Ok(api_key) = env::var("ANTHROPIC_API_KEY") {
            let provider = crate::providers::AnthropicProvider::new(
                api_key,
                env::var("ANTHROPIC_API_BASE")
                    .unwrap_or_else(|_| "https://api.anthropic.com/v1".to_string()),
                env::var("ANTHROPIC_DEFAULT_MODEL")
                    .unwrap_or_else(|_| "claude-3-5-sonnet-20241022".to_string()),
            );
            state
                .by_name
                .insert("anthropic".to_string(), Arc::new(provider));
        }

        state
            .by_name
            .insert("mock".to_string(), Arc::new(MockProvider::new()));
        state.default_provider = Some(env::var("NEXIS_DEFAULT_PROVIDER").unwrap_or_else(|_| {
            ["openai", "anthropic"]
                .into_iter()
                .find(|name| state.by_name.contains_key(*name))
                .unwrap_or("mock")
                .to_string()
        }));

        Self {
            state: RwLock::new(state),
        }
    }

    /// Register a provider
    pub async fn register(&self, name: impl Into<String>, provider: Arc<dyn AIProvider>) {
        let name = name.into();
        let mut state = self.state.write().await;

        if state.by_name.is_empty() {
            state.default_provider = Some(name.clone());
        }

        state.by_name.insert(name, provider);
    }

    /// Get a provider by name
    pub async fn get(&self, name: &str) -> Option<Arc<dyn AIProvider>> {
        self.state.read().await.by_name.get(name).cloned()
    }

    /// Get the default provider
    pub async fn get_default(&self) -> Option<Arc<dyn AIProvider>> {
        let state = self.state.read().await;
        state
            .default_provider
            .as_ref()
            .and_then(|name| state.by_name.get(name))
            .cloned()
    }

    /// Set the default provider
    pub async fn set_default(&self, name: &str) -> Result<(), ProviderError> {
        let mut state = self.state.write().await;

        if !state.by_name.contains_key(name) {
            return Err(ProviderError::Message(format!(
                "Provider '{}' not found",
                name
            )));
        }

        state.default_provider = Some(name.to_string());
        Ok(())
    }

    /// List all registered providers
    pub async fn list(&self) -> Vec<String> {
        self.state.read().await.by_name.keys().cloned().collect()
    }

    /// Report which providers are registered. This performs no network probes.
    pub async fn health_check(&self) -> HashMap<String, bool> {
        self.state
            .read()
            .await
            .by_name
            .keys()
            .map(|name| (name.clone(), true))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::pin::pin;
    use std::task::Poll;

    use super::*;

    #[tokio::test]
    async fn first_registration_supplies_default_until_selection_changes() {
        let registry = ProviderRegistry::new();
        let a: Arc<dyn AIProvider> = Arc::new(MockProvider::new());
        let b: Arc<dyn AIProvider> = Arc::new(MockProvider::new());

        assert!(registry.get_default().await.is_none());
        assert_eq!(
            registry.set_default("missing").await,
            Err(ProviderError::Message(
                "Provider 'missing' not found".into()
            ))
        );
        assert!(registry.get_default().await.is_none());
        assert!(registry.get("b").await.is_none());

        registry.register("a", Arc::clone(&a)).await;
        assert!(Arc::ptr_eq(&registry.get_default().await.unwrap(), &a));

        registry.register("b", Arc::clone(&b)).await;
        assert!(Arc::ptr_eq(&registry.get("b").await.unwrap(), &b));
        assert!(Arc::ptr_eq(&registry.get_default().await.unwrap(), &a));

        registry.set_default("b").await.unwrap();
        assert!(Arc::ptr_eq(&registry.get_default().await.unwrap(), &b));

        let mut names = registry.list().await;
        names.sort();
        assert_eq!(names, ["a", "b"]);
        assert_eq!(
            registry.health_check().await,
            HashMap::from([("a".to_string(), true), ("b".to_string(), true)])
        );
    }

    #[tokio::test]
    async fn queued_selection_registration_and_lookup_all_complete() {
        let previous: Arc<dyn AIProvider> = Arc::new(MockProvider::new());
        let a: Arc<dyn AIProvider> = Arc::new(MockProvider::new());
        let incoming: Arc<dyn AIProvider> = Arc::new(MockProvider::new());

        for (selected_name, registered_name, expected_selection, expected_provider) in [
            ("a", "b", Ok(()), &a),
            ("a", "a", Ok(()), &incoming),
            (
                "missing",
                "b",
                Err(ProviderError::Message(
                    "Provider 'missing' not found".to_string(),
                )),
                &previous,
            ),
        ] {
            let registry = ProviderRegistry::new();
            registry.register("previous", Arc::clone(&previous)).await;
            registry.register("a", Arc::clone(&a)).await;

            // Queue the operations in the order that exposed the deadlock.
            let barrier = registry.state.write().await;
            let mut select = pin!(registry.set_default(selected_name));
            let mut register = pin!(registry.register(registered_name, Arc::clone(&incoming)));
            let mut lookup = pin!(registry.get_default());
            assert!(futures::poll!(select.as_mut()).is_pending());
            assert!(futures::poll!(register.as_mut()).is_pending());
            assert!(futures::poll!(lookup.as_mut()).is_pending());
            drop(barrier);

            assert_eq!(
                futures::poll!(select.as_mut()),
                Poll::Ready(expected_selection)
            );
            assert!(futures::poll!(register.as_mut()).is_ready());
            let Poll::Ready(Some(provider)) = futures::poll!(lookup.as_mut()) else {
                panic!("queued default lookup did not return a provider");
            };
            assert!(Arc::ptr_eq(&provider, expected_provider));
        }
    }
}
