use std::hint::black_box;

use criterion::{criterion_group, criterion_main, BatchSize, Criterion};
use nexis_doc::CRDTDocument;
use yrs::{Doc, Text, Transact};

fn sample_update() -> Vec<u8> {
    let source = Doc::with_client_id(1);
    let text = source.get_or_insert_text("content");
    let mut txn = source.transact_mut();
    text.insert(&mut txn, 0, &"Synthetic text 文\n".repeat(64));
    txn.encode_update_v1()
}

fn benchmark_apply_update(c: &mut Criterion) {
    let update = sample_update();
    c.bench_function("crdt/apply_update", |b| {
        b.iter_batched(
            CRDTDocument::new,
            |doc| {
                doc.apply_update(black_box(&update))
                    .expect("benchmark update should succeed");
            },
            BatchSize::SmallInput,
        );
    });
}

fn benchmark_encode_update(c: &mut Criterion) {
    let doc = CRDTDocument::new();
    doc.apply_update(&sample_update())
        .expect("benchmark update should succeed");
    assert!(!doc.get_content().is_empty());

    c.bench_function("crdt/encode_update", |b| {
        b.iter(|| {
            black_box(doc.encode_update());
        });
    });
}

criterion_group!(
    crdt_benches,
    benchmark_apply_update,
    benchmark_encode_update
);
criterion_main!(crdt_benches);
