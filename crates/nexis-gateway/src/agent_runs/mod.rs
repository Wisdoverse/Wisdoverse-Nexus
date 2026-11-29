//! Explicitly invoked, bounded and permission-scoped room agents.

pub mod application;
pub mod domain;
pub mod infrastructure;
pub mod interfaces;
#[cfg(feature = "persistence-sqlx")]
pub mod postgres;
pub mod repository;

pub use application::{AgentApplication, AgentProvider, ProviderEvent, ProviderRequest, RunActor};
pub use interfaces::{routes, AgentInterfaceState};
pub use repository::{RunRepository, RunSubjectRecord};
