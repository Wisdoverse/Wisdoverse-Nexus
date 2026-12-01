//! Run with `cargo test --release -p nexis-ai --test a2a_discovery_benchmark -- --ignored --nocapture`.

use std::{hint::black_box, time::Instant};

use nexis_ai::a2a::{
    AgentFilter, AgentId, AgentProfile, AgentRegistry, AgentStatus, Capability, DiscoveryQuery,
};

fn registry(size: usize) -> AgentRegistry {
    let mut registry = AgentRegistry::new();
    for index in 0..size {
        let name = format!("worker-{index:05}");
        let mut profile = AgentProfile::new(
            AgentId::parse("acme", "platform", &name),
            format!("Worker {index:05}"),
            format!("https://agents.example.com/{name}"),
        )
        .with_capability(if index % 4 == 0 {
            Capability::new("review", "Code review")
        } else {
            Capability::new("summarize", "Summarization")
        });
        if index % 2 == 1 {
            profile.status = AgentStatus::Busy;
        }
        registry.register(profile);
    }
    registry
}

fn thread_cpu_ns() -> Option<u64> {
    // Linux scheduled CPU time excludes time preempted by other workloads.
    std::fs::read_to_string("/proc/thread-self/schedstat")
        .ok()?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

fn measure(
    label: &str,
    registry: &AgentRegistry,
    query: &DiscoveryQuery,
    stride: usize,
    iterations: u32,
) {
    let expected_total = registry.agents.len().div_ceil(stride);
    let offset = query.offset.unwrap_or_default();
    let count = query.limit.unwrap_or(expected_total);
    let expected_indices = (0..registry.agents.len())
        .step_by(stride)
        .skip(offset)
        .take(count);
    let result = registry.query(query);
    assert_eq!(result.total, expected_total, "{label}");
    assert!(result
        .agents
        .iter()
        .map(|agent| &agent.agent_id)
        .eq(expected_indices.map(|index| &registry.agents[index].agent_id)));
    drop(result);

    for _ in 0..20 {
        drop(black_box(registry.query(query)));
    }
    let cpu_start = thread_cpu_ns();
    let wall_start = Instant::now();
    for _ in 0..iterations {
        drop(black_box(black_box(registry).query(black_box(query))));
    }
    let wall = wall_start.elapsed().as_secs_f64() * 1e9 / f64::from(iterations);
    let cpu = cpu_start
        .zip(thread_cpu_ns())
        .map(|(start, end)| format!("{:.3}", (end - start) as f64 / f64::from(iterations)))
        .unwrap_or_default();
    println!("a2a_bench,{label},{iterations},{wall:.3},{cpu}");
}

#[test]
#[ignore = "release microbenchmark"]
fn discovery_query() {
    let small = registry(64);
    let large = registry(10_000);
    let page = DiscoveryQuery {
        offset: Some(5_000),
        limit: Some(20),
        ..DiscoveryQuery::default()
    };
    println!("a2a_bench,scenario,iterations,wall_ns_per_query,cpu_ns_per_query");
    measure("page_10000", &large, &page, 1, 200);
    measure(
        "status_page_10000",
        &large,
        &DiscoveryQuery {
            filter: AgentFilter {
                status: Some(AgentStatus::Healthy),
                ..AgentFilter::default()
            },
            offset: Some(2_500),
            ..page.clone()
        },
        2,
        200,
    );
    measure(
        "capability_page_10000",
        &large,
        &DiscoveryQuery {
            filter: AgentFilter {
                required_capability: Some("review".into()),
                ..AgentFilter::default()
            },
            offset: Some(1_250),
            ..page.clone()
        },
        4,
        200,
    );
    measure("full_10000", &large, &DiscoveryQuery::default(), 1, 100);
    measure(
        "page_64",
        &small,
        &DiscoveryQuery {
            offset: Some(22),
            ..page
        },
        1,
        5_000,
    );
}
