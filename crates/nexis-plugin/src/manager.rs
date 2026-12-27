use std::collections::{hash_map::Entry, HashMap};
use tokio::sync::RwLock;
use tracing::{info, warn};

use crate::error::PluginError;
use crate::plugin::{Command, Member, Plugin, Response};

/// Manages plugin lifecycle, registration, and dispatch
pub struct PluginManager {
    plugins: RwLock<HashMap<String, Box<dyn Plugin>>>,
}

impl PluginManager {
    pub fn new() -> Self {
        Self {
            plugins: RwLock::new(HashMap::new()),
        }
    }

    /// Initialize outside the lock. The first insertion wins a registration race.
    pub async fn register<P: Plugin + 'static>(&self, mut plugin: P) -> Result<(), PluginError> {
        let name = plugin.name().to_string();

        let duplicate = || PluginError::InitFailed(format!("Plugin '{name}' already registered"));
        if self.plugins.read().await.contains_key(&name) {
            return Err(duplicate());
        }

        plugin.on_init().await.map_err(|e| {
            PluginError::InitFailed(format!("Plugin '{}' init failed: {}", name, e))
        })?;

        let version = plugin.version().to_owned();
        let mut plugins = self.plugins.write().await;
        let Entry::Vacant(slot) = plugins.entry(name.clone()) else {
            drop(plugins);
            plugin.on_teardown().await?;
            return Err(duplicate());
        };
        slot.insert(Box::new(plugin));
        drop(plugins);
        info!(plugin = %name, version, "Plugin registered");
        Ok(())
    }

    /// Remove the plugin before teardown. A hook error leaves it unregistered.
    pub async fn unregister(&self, name: &str) -> Result<(), PluginError> {
        let mut plugin = self
            .plugins
            .write()
            .await
            .remove(name)
            .ok_or_else(|| PluginError::NotFound(name.to_string()))?;
        plugin.on_teardown().await?;
        info!(plugin = %name, "Plugin unregistered");
        Ok(())
    }

    /// List registered plugin names
    pub async fn list_plugins(&self) -> Vec<String> {
        self.plugins.read().await.keys().cloned().collect()
    }

    /// Dispatch a message through all plugins (error-isolated)
    pub async fn dispatch_message(&self, message: &mut crate::plugin::Message) {
        let plugins = self.plugins.read().await;
        for (name, plugin) in plugins.iter() {
            if let Err(e) = plugin.on_message(message) {
                warn!(plugin = %name, error = %e, "Plugin message hook failed");
            }
        }
    }

    /// Dispatch member join event
    pub async fn dispatch_member_join(&self, member: &Member, room_id: &str) {
        let plugins = self.plugins.read().await;
        for (name, plugin) in plugins.iter() {
            if let Err(e) = plugin.on_member_join(member, room_id) {
                warn!(plugin = %name, error = %e, "Plugin member_join hook failed");
            }
        }
    }

    /// Dispatch member leave event
    pub async fn dispatch_member_leave(&self, member: &Member, room_id: &str) {
        let plugins = self.plugins.read().await;
        for (name, plugin) in plugins.iter() {
            if let Err(e) = plugin.on_member_leave(member, room_id) {
                warn!(plugin = %name, error = %e, "Plugin member_leave hook failed");
            }
        }
    }

    /// Dispatch a command. Returns first non-None response.
    pub async fn dispatch_command(
        &self,
        command: &Command,
    ) -> Result<Option<Response>, PluginError> {
        let plugins = self.plugins.read().await;
        for (name, plugin) in plugins.iter() {
            match plugin.on_command(command) {
                Ok(Some(response)) => return Ok(Some(response)),
                Ok(None) => continue,
                Err(e) => {
                    warn!(plugin = %name, error = %e, "Plugin command hook failed");
                }
            }
        }
        Ok(None)
    }
}

impl Default for PluginManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    struct Probe(Arc<AtomicUsize>);

    #[async_trait::async_trait]
    impl Plugin for Probe {
        fn name(&self) -> &str {
            "probe"
        }
        fn version(&self) -> &str {
            "1"
        }
        async fn on_init(&mut self) -> Result<(), PluginError> {
            tokio::task::yield_now().await;
            Ok(())
        }
        async fn on_teardown(&mut self) -> Result<(), PluginError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    #[tokio::test]
    async fn concurrent_registration_keeps_one_winner() {
        let manager = PluginManager::new();
        let stops = Arc::new(AtomicUsize::new(0));
        let register = || manager.register(Probe(stops.clone()));
        let (a, b) = tokio::join!(register(), register());
        assert_ne!(a.is_ok(), b.is_ok());
        assert_eq!(manager.list_plugins().await, ["probe"]);
        assert_eq!(stops.load(Ordering::SeqCst), 1);
        manager.unregister("probe").await.unwrap();
        assert_eq!(stops.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn removal_calls_teardown_once_per_registration() {
        let manager = PluginManager::new();
        let stops = Arc::new(AtomicUsize::new(0));
        for n in 1..=3 {
            manager.register(Probe(stops.clone())).await.unwrap();
            manager.unregister("probe").await.unwrap();
            assert!(matches!(
                manager.unregister("probe").await,
                Err(PluginError::NotFound(_))
            ));
            assert_eq!(stops.load(Ordering::SeqCst), n);
        }
    }
}
