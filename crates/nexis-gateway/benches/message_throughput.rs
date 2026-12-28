use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};
use tokio::runtime::Builder;

pub mod common;
pub use common::http;
use common::{send_batch, SENDER};

fn benchmark_message_throughput(c: &mut Criterion) {
    let runtime = Builder::new_current_thread().enable_all().build().unwrap();
    let auth = http::auth_header(SENDER);
    let mut group = c.benchmark_group("message/throughput");
    for batch in [1u64, 10, 100] {
        group.throughput(Throughput::Elements(batch));
        group.bench_function(BenchmarkId::new("send_batch", batch), |b| {
            send_batch(b, &runtime, &auth, batch);
        });
    }
}

criterion_group!(message_benches, benchmark_message_throughput);
criterion_main!(message_benches);
