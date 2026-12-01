//! Discovery and registry types for A2A agents.

use serde::{Deserialize, Serialize};

use crate::agent::AgentProfile;

/// Agent health and availability state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AgentStatus {
    /// Agent is healthy and ready to accept work.
    #[default]
    Healthy,
    /// Agent is available but currently saturated.
    Busy,
    /// Agent is serving traffic in a degraded state.
    Degraded,
    /// Agent is unavailable.
    Offline,
}

/// Filter criteria used during agent discovery.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AgentFilter {
    /// Optional status to match.
    pub status: Option<AgentStatus>,
    /// Optional capability id or name that must be supported.
    pub required_capability: Option<String>,
    /// Optional owning organization filter.
    pub org: Option<String>,
    /// Optional owning team filter.
    pub team: Option<String>,
}

/// Discovery query parameters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DiscoveryQuery {
    /// Filter criteria to apply.
    pub filter: AgentFilter,
    /// Maximum number of results to return.
    pub limit: Option<usize>,
    /// Zero-based offset into the matching result set.
    pub offset: Option<usize>,
}

/// Discovery response payload.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DiscoveryResult {
    /// Matching agent profiles for this query page.
    pub agents: Vec<AgentProfile>,
    /// Total count of matching profiles before pagination.
    pub total: usize,
}

/// In-memory registry for discovered/registered agents.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AgentRegistry {
    /// In-memory list of known agent profiles.
    pub agents: Vec<AgentProfile>,
}

impl AgentRegistry {
    /// Creates an empty in-memory registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers an agent profile in this registry.
    pub fn register(&mut self, profile: AgentProfile) {
        self.agents.push(profile);
    }

    /// Queries the registry using filter and pagination parameters.
    #[must_use]
    pub fn query(&self, query: &DiscoveryQuery) -> DiscoveryResult {
        let AgentFilter {
            status,
            required_capability,
            org,
            team,
        } = &query.filter;
        let offset = query.offset.unwrap_or_default();
        let limit = query.limit.unwrap_or(usize::MAX);

        if status.is_none() && required_capability.is_none() && org.is_none() && team.is_none() {
            let total = self.agents.len();
            let start = offset.min(total);
            let end = start.saturating_add(limit).min(total);
            return DiscoveryResult {
                agents: self.agents[start..end].to_vec(),
                total,
            };
        }

        let mut result = DiscoveryResult::default();
        for profile in &self.agents {
            if status.is_some_and(|status| profile.status != status)
                || org
                    .as_deref()
                    .is_some_and(|org| profile.identity.org != org)
                || team
                    .as_deref()
                    .is_some_and(|team| profile.agent_id.team() != Some(team))
                || required_capability.as_deref().is_some_and(|required| {
                    profile.capabilities.find_by_name(required).is_none()
                        && profile.capabilities.find_by_id(required).is_none()
                })
            {
                continue;
            }

            if result.total >= offset && result.agents.len() < limit {
                result.agents.push(profile.clone());
            }
            result.total += 1;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::agent::{AgentId, Capability};

    const STATUSES: [AgentStatus; 4] = [
        AgentStatus::Healthy,
        AgentStatus::Busy,
        AgentStatus::Degraded,
        AgentStatus::Offline,
    ];

    #[test]
    fn empty_team_requires_an_explicit_empty_component() {
        let mut registry = AgentRegistry::new();
        registry.register(AgentProfile::new(
            AgentId::new("agent://acme"),
            "Absent",
            "",
        ));
        registry.register(AgentProfile::new(
            AgentId::new("agent://acme/"),
            "Empty",
            "",
        ));

        let result = registry.query(&DiscoveryQuery {
            filter: AgentFilter {
                team: Some(String::new()),
                ..AgentFilter::default()
            },
            ..DiscoveryQuery::default()
        });

        assert_eq!(result.total, 1);
        assert_eq!(result.agents.len(), 1);
        assert_eq!(result.agents[0].name, "Empty");
    }

    fn reference(agents: &[AgentProfile], query: &DiscoveryQuery) -> DiscoveryResult {
        let mut matches = agents.to_vec();
        let filter = &query.filter;
        matches.retain(|profile| {
            let team = profile
                .agent_id
                .as_str()
                .strip_prefix("agent://")
                .and_then(|path| {
                    let segments = path.split('/').collect::<Vec<_>>();
                    segments.get(1).copied()
                });
            filter.status.iter().all(|status| *status == profile.status)
                && filter.org.iter().all(|org| *org == profile.identity.org)
                && filter
                    .team
                    .iter()
                    .all(|wanted| team == Some(wanted.as_str()))
                && filter.required_capability.iter().all(|wanted| {
                    profile.capabilities.capabilities.iter().any(|capability| {
                        capability.capability_id == *wanted || capability.name == *wanted
                    })
                })
        });
        DiscoveryResult {
            total: matches.len(),
            agents: matches
                .into_iter()
                .skip(query.offset.unwrap_or_default())
                .take(query.limit.unwrap_or(usize::MAX))
                .collect(),
        }
    }

    fn profile(kind: usize, position: usize) -> AgentProfile {
        let uri = [
            "agent://uri-org/core/reviewer",
            "agent://uri-org/core/reviewer",
            "agent://uri-org/core/reviewer",
            "agent://uri-org/Core/reviewer",
            "agent://uri-org//reviewer",
            "agent://uri-org",
            "legacy/uri-org/core",
            "agent://uri-org/core/reviewer/extra",
        ][kind];
        let mut profile = AgentProfile::new(AgentId::new(uri), position.to_string(), "endpoint");
        profile.identity.org = ["identity-org", "identity-org", "", "URI-Org"][kind % 4].into();
        profile.status = STATUSES[kind.saturating_sub(1) % STATUSES.len()];
        match kind {
            0 => profile.with_capability(Capability::new("review", "Review code")),
            1 => profile.with_capability(Capability::new("other", "review")),
            2 => profile.with_capability(Capability::new("", "review")),
            _ => profile,
        }
    }

    fn window() -> impl Strategy<Value = Option<usize>> {
        prop_oneof![
            Just(None),
            (0..12usize).prop_map(Some),
            Just(Some(usize::MAX))
        ]
    }

    proptest! {
        #[test]
        fn query_matches_reference(
            kinds in prop::collection::vec(0..8usize, 0..32),
            status in prop::option::of(prop::sample::select(STATUSES.to_vec())),
            org in prop::option::of(prop::sample::select(vec!["identity-org", "", "uri-org", "URI-Org"])),
            team in prop::option::of(prop::sample::select(vec!["core", "Core", "", " core"])),
            capability in prop::option::of(prop::sample::select(vec!["review", "Review code", "other", "", "REVIEW"])),
            offset in window(),
            limit in window(),
        ) {
            let mut registry = AgentRegistry::new();
            for (position, kind) in kinds.into_iter().enumerate() {
                registry.register(profile(kind, position));
            }
            let encoded = serde_json::to_value(&registry).unwrap();
            let mut registry: AgentRegistry = serde_json::from_value(encoded).unwrap();

            if !registry.agents.is_empty() {
                let matching = profile(0, registry.agents.len());
                registry.agents.insert(0, matching.clone());
                registry.agents.push(profile(1, registry.agents.len()));
                registry.agents.push(matching);
            }
            let queries = [
                DiscoveryQuery {
                    filter: AgentFilter {
                        status,
                        org: org.map(str::to_owned),
                        team: team.map(str::to_owned),
                        required_capability: capability.map(str::to_owned),
                    },
                    limit,
                    offset,
                },
                DiscoveryQuery {
                    limit,
                    offset,
                    ..DiscoveryQuery::default()
                },
                DiscoveryQuery {
                    filter: AgentFilter {
                        status: Some(AgentStatus::Healthy),
                        org: Some("identity-org".into()),
                        team: Some("core".into()),
                        required_capability: Some("review".into()),
                    },
                    limit: Some(2),
                    offset: Some(1),
                },
            ];
            for query in &queries {
                let actual = registry.query(query);
                let expected = reference(&registry.agents, query);
                prop_assert_eq!(
                    serde_json::to_value(actual).unwrap(),
                    serde_json::to_value(expected).unwrap(),
                    "query {:?}", query
                );
            }
        }
    }
}
