//! Media routing interfaces and default implementation.

use uuid::Uuid;

use super::MediaTrack;

/// Interface for forwarding media between participants.
pub trait MediaRouter {
    /// Compute recipient participants for media from `sender_id` on `track`.
    fn route_media(sender_id: Uuid, track: MediaTrack, participants: &[Uuid]) -> Vec<Uuid>;
    /// React to a keyframe request from a participant for a specific track.
    fn handle_keyframe(participant_id: Uuid, track: MediaTrack);
}

/// Default in-memory media router behavior.
#[derive(Debug, Clone, Copy, Default)]
pub struct DefaultMediaRouter;

impl MediaRouter for DefaultMediaRouter {
    fn route_media(sender_id: Uuid, _track: MediaTrack, participants: &[Uuid]) -> Vec<Uuid> {
        participants
            .iter()
            .copied()
            .filter(|participant_id| participant_id != &sender_id)
            .collect()
    }

    fn handle_keyframe(_participant_id: Uuid, _track: MediaTrack) {}
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use uuid::Uuid;

    use crate::sfu::{MediaTrack, SfuConfig, SfuRoom};

    use super::{DefaultMediaRouter, MediaRouter};

    #[test]
    fn route_media_returns_other_participants_with_mixed_subscriptions() {
        let mut room = SfuRoom::new(SfuConfig {
            max_participants: 4,
            video_codec: "vp9".into(),
            audio_codec: "opus".into(),
        });
        let sender = room.join_room();
        let expected = [
            MediaTrack::Audio,
            MediaTrack::Video,
            MediaTrack::ScreenShare,
        ]
        .map(|track| {
            let participant = room.join_room();
            room.subscribe_track(participant, track);
            participant
        });
        let payload = vec![9, 8, 7];
        room.publish_track(sender, MediaTrack::Video, payload.clone());
        let participants = room.participants().iter().copied().collect::<Vec<_>>();

        let recipients = DefaultMediaRouter::route_media(sender, MediaTrack::Video, &participants);

        assert_eq!(recipients.len(), expected.len());
        assert_eq!(
            recipients.into_iter().collect::<HashSet<_>>(),
            HashSet::from(expected)
        );
        assert_eq!(
            room.latest_payload(sender, MediaTrack::Video),
            Some(payload)
        );
    }

    #[test]
    fn handle_keyframe_is_noop_for_now() {
        let participant_id = Uuid::new_v4();
        DefaultMediaRouter::handle_keyframe(participant_id, MediaTrack::ScreenShare);
    }
}
