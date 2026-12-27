//! Skill registry abstraction and in-memory implementation.

use std::collections::HashMap;
use std::sync::RwLock;

use async_trait::async_trait;

use crate::error::{SkillError, SkillResult};
use crate::skill::Skill;

/// Registry operations for storing and retrieving skills.
#[async_trait]
pub trait SkillRegistry: Send + Sync {
    /// Register a new skill.
    async fn register(&self, skill: Skill) -> SkillResult<()>;

    /// Retrieve a skill by id.
    async fn get(&self, id: &str) -> SkillResult<Option<Skill>>;

    /// List all registered skills.
    async fn list(&self) -> SkillResult<Vec<Skill>>;

    /// Remove a skill by id.
    async fn remove(&self, id: &str) -> SkillResult<bool>;
}

/// In-memory skill registry suitable for local runtime use and tests.
#[derive(Default)]
pub struct InMemorySkillRegistry {
    skills: RwLock<HashMap<String, Skill>>,
}

impl InMemorySkillRegistry {
    /// Create an empty in-memory registry.
    #[must_use]
    pub fn new() -> Self {
        Self {
            skills: RwLock::new(HashMap::new()),
        }
    }
}

#[async_trait]
impl SkillRegistry for InMemorySkillRegistry {
    async fn register(&self, skill: Skill) -> SkillResult<()> {
        let mut skills = self
            .skills
            .write()
            .map_err(|err| SkillError::Execution(err.to_string()))?;
        let id = skill.metadata.id.clone();

        if skills.contains_key(&id) {
            return Err(SkillError::AlreadyExists(id));
        }

        skills.insert(id, skill);
        Ok(())
    }

    async fn get(&self, id: &str) -> SkillResult<Option<Skill>> {
        let skills = self
            .skills
            .read()
            .map_err(|err| SkillError::Execution(err.to_string()))?;
        Ok(skills.get(id).cloned())
    }

    async fn list(&self) -> SkillResult<Vec<Skill>> {
        let skills = self
            .skills
            .read()
            .map_err(|err| SkillError::Execution(err.to_string()))?;
        Ok(skills.values().cloned().collect())
    }

    async fn remove(&self, id: &str) -> SkillResult<bool> {
        let mut skills = self
            .skills
            .write()
            .map_err(|err| SkillError::Execution(err.to_string()))?;
        Ok(skills.remove(id).is_some())
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::task::{Context, Poll, Waker};

    use super::*;
    use crate::skill::SkillMetadata;

    #[test]
    fn first_registration_wins_until_its_key_is_removed() {
        let scenario = async {
            for (first, next) in [("alpha", "beta"), ("beta", "alpha")] {
                let registry = InMemorySkillRegistry::new();
                let skill = |id, name| Skill::new(SkillMetadata::new(id, name, ""));
                registry.register(skill("other", "neighbor")).await.unwrap();
                registry.register(skill("target", first)).await.unwrap();
                assert!(matches!(
                    registry.register(skill("target", next)).await,
                    Err(SkillError::AlreadyExists(id)) if id == "target"
                ));
                assert_eq!(
                    registry.get("target").await.unwrap().unwrap().metadata.name,
                    first
                );
                assert!(registry.remove("target").await.unwrap());
                assert!(!registry.remove("target").await.unwrap());
                assert!(registry.get("target").await.unwrap().is_none());
                registry.register(skill("target", next)).await.unwrap();
                assert_eq!(
                    registry.get("target").await.unwrap().unwrap().metadata.name,
                    next
                );
                assert_eq!(
                    registry.get("other").await.unwrap().unwrap().metadata.name,
                    "neighbor"
                );
            }
        };
        // The in-memory registry completes without an async runtime.
        assert_eq!(
            std::pin::pin!(scenario).poll(&mut Context::from_waker(Waker::noop())),
            Poll::Ready(())
        );
    }
}
