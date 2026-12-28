use criterion::{BatchSize, Bencher};
use nexis_gateway::build_routes;
use tokio::runtime::Runtime;

#[path = "../../tests/common/http.rs"]
pub mod http;
#[path = "../../tests/common/rooms.rs"]
pub mod rooms;

pub const SENDER: &str = "bench-user";

pub fn send_batch(b: &mut Bencher<'_>, runtime: &Runtime, auth: &str, count: u64) {
    b.iter_batched_ref(
        || {
            let app = build_routes();
            let room_id =
                runtime.block_on(rooms::create_room(&app, auth, "bench-room", "benchmark"));
            (app, room_id)
        },
        |(app, room_id)| {
            runtime.block_on(async {
                for index in 0..count {
                    let text = format!("message-{index}");
                    rooms::send_message(app, auth, room_id, SENDER, &text, 201).await;
                }
            });
        },
        BatchSize::PerIteration,
    );
}
