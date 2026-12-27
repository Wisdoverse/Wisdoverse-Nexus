use axum::{body::Body, http::Request};
use criterion::{criterion_group, criterion_main, BatchSize, BenchmarkId, Criterion, Throughput};
use nexis_gateway::build_routes;
use tokio::runtime::Builder;

pub mod common;
pub use common::http;
use common::{rooms, send_batch, SENDER};

fn benchmark_routing(c: &mut Criterion) {
    let runtime = Builder::new_current_thread().enable_all().build().unwrap();
    let app = build_routes();
    c.bench_function("routing/health_latency", |b| {
        b.iter(|| {
            let request = Request::get("/health").body(Body::empty()).unwrap();
            runtime.block_on(http::send(&app, request, 200));
        });
    });

    let auth = http::auth_header(SENDER);
    let mut group = c.benchmark_group("routing/create_room");
    group.throughput(Throughput::Elements(1));
    group.bench_function(BenchmarkId::new("throughput", "single"), |b| {
        b.iter_batched_ref(
            build_routes,
            |app| runtime.block_on(rooms::create_room(app, &auth, "bench-room", "benchmark")),
            BatchSize::PerIteration,
        );
    });
    group.finish();

    let mut group = c.benchmark_group("routing/send_message");
    group.throughput(Throughput::Elements(1));
    group.bench_function(BenchmarkId::new("throughput", "single_room"), |b| {
        send_batch(b, &runtime, &auth, 1);
    });
}

criterion_group!(routing_benches, benchmark_routing);
criterion_main!(routing_benches);
