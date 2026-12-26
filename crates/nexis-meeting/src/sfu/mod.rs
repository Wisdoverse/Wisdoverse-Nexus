//! SFU types and in-memory room management.

mod router;

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub use router::{DefaultMediaRouter, MediaRouter};

/// Runtime SFU configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SfuConfig {
    /// Hard cap used by callers when admitting participants.
    pub max_participants: u16,
    /// Preferred video codec name (for example, `vp9`).
    pub video_codec: String,
    /// Preferred audio codec name (for example, `opus`).
    pub audio_codec: String,
}

/// Supported media tracks for publish/subscribe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaTrack {
    Audio,
    Video,
    ScreenShare,
}

impl MediaTrack {
    fn index(self) -> usize {
        match self {
            Self::Audio => 0,
            Self::Video => 1,
            Self::ScreenShare => 2,
        }
    }
}

const TRACK_COUNT: usize = 3;

#[derive(Debug, Clone, Default)]
struct ParticipantMedia {
    payloads: [Option<Vec<u8>>; TRACK_COUNT],
    subscribed: [bool; TRACK_COUNT],
}

/// In-memory SFU room state.
#[derive(Debug, Clone)]
pub struct SfuRoom {
    config: SfuConfig,
    participants: HashSet<Uuid>,
    media: HashMap<Uuid, ParticipantMedia>,
}

impl SfuRoom {
    /// Create a new in-memory SFU room with the provided runtime configuration.
    pub fn new(config: SfuConfig) -> Self {
        Self {
            config,
            participants: HashSet::new(),
            media: HashMap::new(),
        }
    }

    /// Return immutable room configuration.
    pub fn config(&self) -> &SfuConfig {
        &self.config
    }

    /// Return the active participant identifiers currently in the room.
    pub fn participants(&self) -> &HashSet<Uuid> {
        &self.participants
    }

    /// Add a participant to the room and return the generated participant ID.
    ///
    /// Note: This method does not enforce capacity limits. Use [`Self::try_join_room`]
    /// for capacity-checked joins.
    pub fn join_room(&mut self) -> Uuid {
        let participant_id = Uuid::new_v4();
        self.participants.insert(participant_id);
        participant_id
    }

    /// Try to add a participant with capacity check.
    ///
    /// Returns `Ok(participant_id)` if the room has capacity, or
    /// `Err(MeetingError::RoomCapacityExceeded)` if at max_participants.
    pub fn try_join_room(&mut self) -> crate::error::MeetingResult<Uuid> {
        if self.participants.len() >= self.config.max_participants as usize {
            return Err(crate::error::MeetingError::RoomCapacityExceeded {
                max_participants: self.config.max_participants,
            });
        }
        Ok(self.join_room())
    }

    /// Remove a participant and any room state owned by that participant.
    ///
    /// Returns the participant ID that was requested to leave.
    pub fn leave_room(&mut self, participant_id: Uuid) -> Uuid {
        self.participants.remove(&participant_id);
        self.media.remove(&participant_id);
        participant_id
    }

    /// Publish or replace the latest payload for a participant's media track.
    ///
    /// Publishing is ignored when the participant is not a room member.
    pub fn publish_track(&mut self, participant_id: Uuid, track: MediaTrack, payload: Vec<u8>) {
        if self.participants.contains(&participant_id) {
            let media = self.media.entry(participant_id).or_default();
            media.payloads[track.index()] = Some(payload);
        }
    }

    /// Subscribe a participant to a media track.
    ///
    /// Subscriptions are ignored when the participant is not a room member.
    pub fn subscribe_track(&mut self, participant_id: Uuid, track: MediaTrack) {
        if self.participants.contains(&participant_id) {
            let media = self.media.entry(participant_id).or_default();
            media.subscribed[track.index()] = true;
        }
    }

    /// Get the most recent payload published by a participant for the given track.
    pub fn latest_payload(&self, participant_id: Uuid, track: MediaTrack) -> Option<Vec<u8>> {
        self.media.get(&participant_id)?.payloads[track.index()].clone()
    }

    /// Check whether a participant is subscribed to a media track.
    pub fn is_subscribed(&self, participant_id: Uuid, track: MediaTrack) -> bool {
        self.media
            .get(&participant_id)
            .is_some_and(|media| media.subscribed[track.index()])
    }
}

#[cfg(test)]
mod tests {
    use super::{MediaTrack, SfuConfig, SfuRoom};
    use crate::error::MeetingError;
    use uuid::Uuid;

    const TRACKS: [MediaTrack; 3] = [
        MediaTrack::Audio,
        MediaTrack::Video,
        MediaTrack::ScreenShare,
    ];

    fn room(max_participants: u16) -> SfuRoom {
        SfuRoom::new(SfuConfig {
            max_participants,
            video_codec: "vp9".to_owned(),
            audio_codec: "opus".to_owned(),
        })
    }

    fn assert_at_capacity(room: &mut SfuRoom, limit: u16) {
        assert!(matches!(
            room.try_join_room(),
            Err(MeetingError::RoomCapacityExceeded { max_participants }) if max_participants == limit
        ));
    }

    #[test]
    fn only_checked_joins_enforce_capacity() {
        for limit in [0, 1, 2, 3, 4, 5, 10, 42, 1000] {
            let mut room = room(limit);
            assert_eq!(room.config().max_participants, limit);
            for count in 1..=limit {
                let id = room.try_join_room().unwrap();
                assert!(room.participants().contains(&id));
                assert_eq!(room.participants().len(), usize::from(count));
            }
            assert_at_capacity(&mut room, limit);
            assert_eq!(room.participants().len(), usize::from(limit));
            let first = room.join_room();
            let second = room.join_room();
            assert_ne!(first, second);
            assert!(room.participants().contains(&first));
            assert!(room.participants().contains(&second));
            assert_eq!(room.participants().len(), usize::from(limit) + 2);
            assert_at_capacity(&mut room, limit);
        }
    }

    #[test]
    fn repeated_departures_restore_capacity() {
        for (limit, cycles) in [(1, 1), (2, 10)] {
            let mut room = room(limit);
            for _ in 0..cycles {
                let first = room.join_room();
                let second = (limit == 2).then(|| room.try_join_room().unwrap());
                assert_at_capacity(&mut room, limit);
                assert_eq!(room.leave_room(first), first);
                assert!(!room.participants().contains(&first));
                let replacement = room.try_join_room().unwrap();
                assert_at_capacity(&mut room, limit);
                if let Some(second) = second {
                    assert_eq!(room.leave_room(second), second);
                }
                assert_eq!(room.leave_room(replacement), replacement);
                assert!(room.participants().is_empty());
            }
        }
    }

    #[test]
    fn departure_removes_only_the_participants_tracks_and_subscriptions() {
        for (limit, peer_publishes) in [(2, false), (2, true), (4, false), (4, true)] {
            for published in 0..(1 << TRACKS.len()) {
                for subscribed in 0..(1 << TRACKS.len()) {
                    let mut room = room(limit);
                    let leaving = room.join_room();
                    let remaining = room.join_room();
                    assert_eq!(room.participants().len(), 2);

                    for (index, track) in TRACKS.into_iter().enumerate() {
                        if peer_publishes {
                            room.publish_track(remaining, track, vec![index as u8]);
                        }
                        room.subscribe_track(remaining, track);

                        let has_payload = published & (1 << index) != 0;
                        if has_payload {
                            room.publish_track(leaving, track, vec![1, 1, 1]);
                            room.publish_track(leaving, track, vec![9, index as u8]);
                        }
                        assert_eq!(
                            room.latest_payload(leaving, track),
                            has_payload.then(|| vec![9, index as u8])
                        );

                        let has_subscription = subscribed & (1 << index) != 0;
                        if has_subscription {
                            room.subscribe_track(leaving, track);
                        }
                        assert_eq!(room.is_subscribed(leaving, track), has_subscription);
                    }

                    if limit == 2 {
                        assert_at_capacity(&mut room, limit);
                    }
                    assert_eq!(room.leave_room(leaving), leaving);
                    assert!(!room.participants().contains(&leaving));
                    assert!(room.participants().contains(&remaining));
                    for (index, track) in TRACKS.into_iter().enumerate() {
                        assert_eq!(room.latest_payload(leaving, track), None, "{track:?}");
                        assert!(!room.is_subscribed(leaving, track), "{track:?}");
                        assert_eq!(
                            room.latest_payload(remaining, track),
                            peer_publishes.then(|| vec![index as u8])
                        );
                        assert!(room.is_subscribed(remaining, track), "{track:?}");
                    }
                    let replacement = room.try_join_room().unwrap();
                    assert!(room.participants().contains(&replacement));
                }
            }
        }
    }

    #[test]
    fn unknown_and_departed_participants_cannot_publish_or_subscribe() {
        let mut room = room(3);
        let departed = room.join_room();
        room.leave_room(departed);
        for id in [Uuid::nil(), departed] {
            for track in TRACKS {
                room.publish_track(id, track, vec![1, 2, 3]);
                room.subscribe_track(id, track);
                assert_eq!(room.latest_payload(id, track), None);
                assert!(!room.is_subscribed(id, track));
            }
        }
        assert!(room.participants().is_empty());
    }
}
