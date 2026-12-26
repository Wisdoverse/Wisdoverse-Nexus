use criterion::{criterion_group, criterion_main, BatchSize, Criterion};
use nexis_meeting::{MediaTrack, SfuConfig, SfuRoom};

fn config(max_participants: u16) -> SfuConfig {
    SfuConfig {
        max_participants,
        video_codec: "vp9".into(),
        audio_codec: "opus".into(),
    }
}

fn benchmark_join_leave_room(c: &mut Criterion) {
    let config = config(64);
    c.bench_function("sfu/join_leave_room", |b| {
        b.iter_batched(
            || SfuRoom::new(config.clone()),
            |mut room| {
                let participant = room.join_room();
                room.leave_room(participant);
            },
            BatchSize::SmallInput,
        );
    });
}

fn benchmark_publish_subscribe_track(c: &mut Criterion) {
    let config = config(64);
    c.bench_function("sfu/publish_subscribe_track", |b| {
        b.iter_batched(
            || {
                let mut room = SfuRoom::new(config.clone());
                let publisher = room.join_room();
                let subscriber = room.join_room();
                (room, publisher, subscriber, vec![0_u8; 1024])
            },
            |(mut room, publisher, subscriber, payload)| {
                room.publish_track(publisher, MediaTrack::Video, payload);
                room.subscribe_track(subscriber, MediaTrack::Video);
            },
            BatchSize::SmallInput,
        );
    });
}

fn benchmark_publisher_departures(c: &mut Criterion) {
    let mut group = c.benchmark_group("sfu/publisher_departures");
    for count in [16, 512, 4096] {
        group.bench_function(count.to_string(), |b| {
            b.iter_batched_ref(
                || {
                    let mut room = SfuRoom::new(config(count));
                    let mut ids = Vec::with_capacity(usize::from(count));
                    for _ in 0..count {
                        let id = room.try_join_room().unwrap();
                        for track in [
                            MediaTrack::Audio,
                            MediaTrack::Video,
                            MediaTrack::ScreenShare,
                        ] {
                            room.publish_track(id, track, vec![0; 1024]);
                            room.subscribe_track(id, track);
                        }
                        ids.push(id);
                    }
                    (room, ids)
                },
                |(room, ids)| {
                    for &id in ids.iter() {
                        room.leave_room(id);
                    }
                },
                BatchSize::PerIteration,
            );
        });
    }
    group.finish();
}

criterion_group!(
    sfu_benches,
    benchmark_join_leave_room,
    benchmark_publish_subscribe_track,
    benchmark_publisher_departures
);
criterion_main!(sfu_benches);
