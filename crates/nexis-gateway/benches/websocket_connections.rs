use std::{net::SocketAddr, time::Duration};

use criterion::{criterion_group, criterion_main, BatchSize, BenchmarkId, Criterion, Throughput};
use futures::future::join_all;
use nexis_gateway::connection::ServerMessage;
use tokio::{runtime::Builder, time::timeout};

#[path = "../tests/common/ws.rs"]
pub mod ws;

use ws::{auth_message, generate_test_token, start_test_server, TestClient};

async fn authenticate(addr: SocketAddr, clients: &[(String, String)]) -> Vec<TestClient> {
    let connections = clients.iter().map(|(id, frame)| async move {
        let mut client = TestClient::connect(addr).await;
        client.send(frame).await;
        let reply = client.recv_message().await.expect("receive auth reply");
        assert!(
            matches!(&reply, ServerMessage::AuthSuccess { member_id, member_type }
                if member_id == id && member_type == "human"),
            "unexpected auth reply for {id}: {reply:?}"
        );
        client
    });
    timeout(Duration::from_secs(5), join_all(connections))
        .await
        .expect("authenticate WebSocket clients")
}

fn benchmark_websocket_connections(c: &mut Criterion) {
    let runtime = Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let (addr, server) = runtime.block_on(start_test_server());
    let mut group = c.benchmark_group("websocket/connections");
    for concurrent in [1u64, 5, 20] {
        let clients: Vec<_> = (0..concurrent)
            .map(|index| {
                let id = format!("bench-user-{index}");
                let frame = auth_message(&generate_test_token(&id, "human"));
                (id, frame)
            })
            .collect();
        group.throughput(Throughput::Elements(concurrent));
        group.bench_function(BenchmarkId::new("connect_auth", concurrent), |b| {
            b.iter_batched(
                || (),
                |_| runtime.block_on(authenticate(addr, &clients)),
                BatchSize::PerIteration,
            );
        });
    }

    server.abort();
    assert!(runtime
        .block_on(server)
        .is_err_and(|error| error.is_cancelled()));
}

criterion_group!(websocket_benches, benchmark_websocket_connections);
criterion_main!(websocket_benches);
