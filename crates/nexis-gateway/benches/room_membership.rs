use std::hint::black_box;
use std::time::Instant;

use nexis_gateway::rooms::{
    CreateRoomCommand, InviteMemberCommand, RoomApplication, RoomCommandError,
};

const CHECKS: usize = 8_192;
const OWNER: &str = "owner";

fn main() {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(async {
            println!("members,scenario,checks,allowed,forbidden,unexpected,elapsed_ns");
            for count in [1, 32, 4_096, 32_768] {
                measure_authorization(count).await;
            }
        });
}

async fn measure_authorization(count: usize) {
    let application = RoomApplication::default();
    let room = application
        .create_room(CreateRoomCommand {
            name: "synthetic room".into(),
            creator_id: Some(OWNER.into()),
            topic: None,
            #[cfg(feature = "multi-tenant")]
            tenant_id: None,
        })
        .await
        .unwrap();
    let members: Vec<_> = (0..count).map(|id| format!("member-{id:05}")).collect();
    for member_id in &members {
        application
            .invite_member(InviteMemberCommand {
                room_id: room.id.clone(),
                member_id: member_id.clone(),
            })
            .await
            .unwrap();
    }
    let rooms = application.list_rooms_for(OWNER, 1, 0).await.unwrap();
    assert_eq!(rooms.total, 1);
    assert_eq!(rooms.rooms[0].member_count, Some(count));

    for (scenario, fixed_member) in [
        ("owner", Some(OWNER)),
        ("first", Some(members[0].as_str())),
        ("late", Some(members[count - 1].as_str())),
        ("missing", Some("member-99999")),
        ("mixed", None),
    ] {
        let expected = if scenario == "missing" {
            (0, CHECKS, 0)
        } else {
            (CHECKS, 0, 0)
        };
        let member_at = |index: usize| {
            // The odd stride visits every member in each power-of-two fixture.
            fixed_member.unwrap_or_else(|| members[index.wrapping_mul(4051) % count].as_str())
        };

        let _ = black_box(application.authorize(&room.id, member_at(0), false).await);
        let mut allowed = 0;
        let mut forbidden = 0;
        let mut unexpected = 0;
        let start = Instant::now();
        for index in 0..CHECKS {
            match application
                .authorize(black_box(&room.id), black_box(member_at(index)), false)
                .await
            {
                Ok(()) => allowed += 1,
                Err(RoomCommandError::Forbidden) => forbidden += 1,
                Err(_) => unexpected += 1,
            }
        }
        let elapsed_ns = start.elapsed().as_nanos();
        println!("{count},{scenario},{CHECKS},{allowed},{forbidden},{unexpected},{elapsed_ns}");
        assert_eq!((allowed, forbidden, unexpected), expected);
    }
}
