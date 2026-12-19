use std::sync::Arc;

use futures_util::StreamExt;
use matrix_sdk::{
    ruma::{OwnedRoomId, RoomId},
    Client, Room, RoomMemberships,
};
use matrix_sdk_ui::timeline::{LatestEventValue, RoomExt};

use crate::{
    client::{Active, MatrixCore, RoomSession},
    convert::{localpart, messages_from_items, preview_from_content, truncate, typing_member},
    error::CoreError,
    events::CoreEvent,
    model::{MemberSummary, RoomSummary, RoomView},
};

use matrix_sdk::room::ParentSpace;

/// Build room-list snapshots for every joined room.
pub(crate) async fn collect_rooms(client: &Client) -> Vec<RoomSummary> {
    let mut spaces = Vec::new();
    let mut rooms = Vec::new();
    for room in client.joined_rooms() {
        let summary = room_summary(&room).await;
        if summary.is_space {
            spaces.push(summary);
        } else {
            rooms.push(summary);
        }
    }

    spaces.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    rooms.sort_by(|a, b| {
        b.last_activity_ts
            .unwrap_or(0)
            .cmp(&a.last_activity_ts.unwrap_or(0))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    spaces.extend(rooms);
    spaces
}

async fn room_summary(room: &Room) -> RoomSummary {
    let name = room
        .display_name()
        .await
        .map(|name| name.to_string())
        .unwrap_or_else(|_| room.room_id().to_string());

    let (last_message, last_activity_ts) = match room.latest_event().await {
        LatestEventValue::Remote {
            timestamp, content, ..
        }
        | LatestEventValue::Local {
            timestamp, content, ..
        } => (
            Some(truncate(&preview_from_content(&content), 110)),
            Some(timestamp.0.into()),
        ),
        LatestEventValue::RemoteInvite { .. } => (Some("Invited to this room".to_owned()), None),
        LatestEventValue::None => (None, None),
    };

    let mut parent_space_ids = Vec::new();
    if let Ok(stream) = room.parent_spaces().await {
        futures_util::pin_mut!(stream);
        while let Some(parent) = stream.next().await {
            if let Ok(parent) = parent {
                match parent {
                    ParentSpace::Reciprocal(parent)
                    | ParentSpace::WithPowerlevel(parent)
                    | ParentSpace::Illegitimate(parent) => {
                        parent_space_ids.push(parent.room_id().to_string());
                    }
                    ParentSpace::Unverifiable(parent_id) => {
                        parent_space_ids.push(parent_id.to_string());
                    }
                }
            }
        }
        parent_space_ids.sort();
        parent_space_ids.dedup();
    }

    RoomSummary {
        id: room.room_id().to_string(),
        name,
        topic: room.topic(),
        avatar_url: room.avatar_url().map(|url| url.to_string()),
        is_space: room.is_space(),
        is_direct: room.is_direct().await.unwrap_or(false),
        is_encrypted: room.encryption_state().is_encrypted(),
        unread: room.num_unread_messages(),
        mentions: room.num_unread_mentions(),
        members: room.joined_members_count(),
        last_message,
        last_activity_ts,
        parent_space_ids,
    }
}

/// Joined members, sorted by display name.
pub(crate) async fn members_for(room: &Room) -> Vec<MemberSummary> {
    let own = room.own_user_id();
    let mut members = room
        .members(RoomMemberships::JOIN)
        .await
        .unwrap_or_default();
    members.sort_by_key(|member| {
        member
            .display_name()
            .map(str::to_owned)
            .unwrap_or_else(|| localpart(member.user_id()))
            .to_lowercase()
    });
    members
        .into_iter()
        .map(|member| MemberSummary {
            user_id: member.user_id().to_string(),
            display_name: member
                .display_name()
                .map(str::to_owned)
                .unwrap_or_else(|| localpart(member.user_id())),
            avatar_url: member.avatar_url().map(|url| url.to_string()),
            is_own: member.user_id() == own,
        })
        .collect()
}

impl MatrixCore {
    /// Find a joined room by id.
    pub(crate) async fn room_for(&self, active: &Active, room_id: &str) -> Result<Room, CoreError> {
        let room_id =
            RoomId::parse(room_id).map_err(|_| CoreError::RoomNotFound(room_id.to_owned()))?;
        active
            .client
            .get_room(&room_id)
            .ok_or_else(|| CoreError::RoomNotFound(room_id.to_string()))
    }

    /// Return the cached timeline for a room, opening it (and starting its
    /// timeline and typing subscriptions) on first use.
    pub(crate) async fn ensure_timeline(
        &self,
        active: &Arc<Active>,
        room_id: &str,
    ) -> Result<(Room, Arc<matrix_sdk_ui::timeline::Timeline>), CoreError> {
        let room = self.room_for(active, room_id).await?;
        let owned_id: OwnedRoomId = room.room_id().to_owned();

        if let Some(session) = active.rooms.lock().await.get(&owned_id).cloned() {
            return Ok((room, session.timeline.clone()));
        }

        let timeline = Arc::new(room.timeline().await.map_err(CoreError::other)?);
        let (_initial_items, mut timeline_stream) = timeline.subscribe().await;

        // Timeline stream: on any diff, rebuild the snapshot from current
        // items. This keeps conversion independent of the diff library and
        // guarantees edits, reactions to edits and redactions are reflected.
        let timeline_task = {
            let timeline = timeline.clone();
            let inner = Arc::downgrade(&self.inner);
            let room_id = owned_id.to_string();
            tokio::spawn(async move {
                while timeline_stream.next().await.is_some() {
                    let Some(inner) = inner.upgrade() else {
                        break;
                    };
                    let items = timeline.items().await;
                    let messages = messages_from_items(items.iter());
                    inner.emit(CoreEvent::TimelineUpdated {
                        room_id: room_id.clone(),
                        messages,
                    });
                }
            })
        };

        let (typing_guard, mut typing_rx) = room.subscribe_to_typing_notifications();
        let typing_task = {
            let inner = Arc::downgrade(&self.inner);
            let room = room.clone();
            let room_id = owned_id.to_string();
            tokio::spawn(async move {
                use tokio::sync::broadcast::error::RecvError;
                loop {
                    let user_ids = match typing_rx.recv().await {
                        Ok(user_ids) => user_ids,
                        Err(RecvError::Lagged(_)) => continue,
                        Err(RecvError::Closed) => break,
                    };
                    let Some(inner) = inner.upgrade() else {
                        break;
                    };
                    let mut users = Vec::new();
                    for user_id in user_ids {
                        let display_name = room
                            .get_member_no_sync(&user_id)
                            .await
                            .ok()
                            .flatten()
                            .and_then(|member| member.display_name().map(str::to_owned));
                        users.push(typing_member(&user_id, display_name));
                    }
                    inner.emit(CoreEvent::Typing {
                        room_id: room_id.clone(),
                        users,
                    });
                }
            })
        };

        let session = Arc::new(RoomSession::new(
            timeline.clone(),
            vec![timeline_task, typing_task],
            typing_guard,
        ));
        active.rooms.lock().await.insert(owned_id, session);
        Ok((room, timeline))
    }

    /// Open a room and return its current timeline and member list.
    pub async fn open_room(&self, room_id: &str) -> Result<RoomView, CoreError> {
        let active = self.active().await?;
        let (room, timeline) = self.ensure_timeline(&active, room_id).await?;
        let items = timeline.items().await;
        let messages = messages_from_items(items.iter());
        let members = members_for(&room).await;
        Ok(RoomView {
            room_id: room.room_id().to_string(),
            messages,
            members,
        })
    }

    /// Ask the homeserver for older events. Returns `true` when the start of
    /// the room history has been reached.
    pub async fn load_older(&self, room_id: &str) -> Result<bool, CoreError> {
        let active = self.active().await?;
        let (_, timeline) = self.ensure_timeline(&active, room_id).await?;
        timeline
            .paginate_backwards(40)
            .await
            .map_err(CoreError::other)
    }
}
