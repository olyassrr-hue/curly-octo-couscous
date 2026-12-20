use crate::{
    client::new_id,
    error::CoreError,
    model::{CallAction, CallDirection, CallPhase, CallSignal, CallSignalKind, CallState},
    protocol::ClientFrame,
    Core,
};

/// Call state and signaling.
///
/// The core owns the call model. The Swift app renders it, and can forward the
/// `callSignalReceived` events to WebRTC and CallKit without extra state.
impl Core {
    pub async fn call_state(&self) -> Option<CallState> {
        self.inner.call.read().await.clone()
    }

    /// Start an outgoing call in a room and ring the other members.
    pub async fn start_call(&self, room_id: &str, is_video: bool) -> Result<CallState, CoreError> {
        if self.inner.call.read().await.is_some() {
            return Err(CoreError::InvalidInput(
                "A call is already open. End it first.".to_owned(),
            ));
        }
        let room = self
            .inner
            .store
            .room(room_id)?
            .ok_or_else(|| CoreError::RoomNotFound(room_id.to_owned()))?;
        let session = self
            .inner
            .session
            .read()
            .await
            .clone()
            .ok_or(CoreError::NotAuthenticated)?;
        let members = self.inner.store.members(room_id).unwrap_or_default();
        let peer = members.iter().find(|member| !member.is_own).cloned();

        let call = CallState {
            call_id: new_id("call"),
            room_id: room_id.to_owned(),
            room_name: room.name,
            peer_id: peer
                .as_ref()
                .map(|member| member.user_id.clone())
                .unwrap_or_else(|| session.user_id.clone()),
            peer_name: peer
                .as_ref()
                .map(|member| member.display_name.clone())
                .unwrap_or_else(|| room.topic.unwrap_or_else(|| "Room".to_owned())),
            direction: CallDirection::Outgoing,
            phase: CallPhase::Ringing,
            is_video,
            is_muted: false,
            started_at_ms: crate::client::now_ms(),
        };

        self.inner.store.save_call(&call)?;
        self.inner.push_call(Some(call.clone())).await;

        let signal = CallSignal {
            call_id: call.call_id.clone(),
            room_id: call.room_id.clone(),
            kind: CallSignalKind::Invite,
            payload: Some(if is_video { "video" } else { "audio" }.to_owned()),
        };
        if let Err(error) = self.send_call_signal(signal).await {
            self.inner.emit(crate::CoreEvent::Error {
                message: format!("Call invite not sent: {error}"),
            });
        }
        Ok(call)
    }

    /// Apply a user action (accept, decline, hang up, mute, video) to a call.
    pub async fn apply_call_action(
        &self,
        call_id: &str,
        action: CallAction,
    ) -> Result<Option<CallState>, CoreError> {
        let mut call = self
            .inner
            .call
            .read()
            .await
            .clone()
            .ok_or_else(|| CoreError::InvalidInput("There is no open call.".to_owned()))?;
        if !call_id.is_empty() && call.call_id != call_id {
            return Err(CoreError::InvalidInput(
                "That call is no longer open.".to_owned(),
            ));
        }

        let mut signal_kind = None;

        match action {
            CallAction::Accept => {
                call.phase = CallPhase::Active;
                call.started_at_ms = crate::client::now_ms();
                signal_kind = Some(CallSignalKind::Accept);
            }
            CallAction::Decline => {
                call.phase = CallPhase::Ended;
                signal_kind = Some(CallSignalKind::Reject);
            }
            CallAction::Hangup => {
                call.phase = CallPhase::Ended;
                signal_kind = Some(CallSignalKind::Hangup);
            }
            CallAction::Mute => call.is_muted = true,
            CallAction::Unmute => call.is_muted = false,
            CallAction::EnableVideo => call.is_video = true,
            CallAction::DisableVideo => call.is_video = false,
        }

        if let Some(kind) = signal_kind {
            let signal = CallSignal {
                call_id: call.call_id.clone(),
                room_id: call.room_id.clone(),
                kind,
                payload: None,
            };
            if let Err(error) = self.send_call_signal(signal).await {
                self.inner.emit(crate::CoreEvent::Error {
                    message: format!("Call signal not sent: {error}"),
                });
            }
        }

        if call.phase == CallPhase::Ended {
            let _ = self.inner.store.clear_call(&call.room_id);
            self.inner.push_call(None).await;
            Ok(None)
        } else {
            self.inner.store.save_call(&call)?;
            self.inner.push_call(Some(call.clone())).await;
            Ok(Some(call))
        }
    }

    /// Push one signaling frame (SDP offer/answer, ICE candidate, ...) to the
    /// room over the live socket.
    pub async fn send_call_signal(&self, signal: CallSignal) -> Result<(), CoreError> {
        self.inner
            .send_frame(&ClientFrame::CallSignal { signal: &signal })
            .await
    }

    /// Send a raw WebRTC payload for the active call.
    pub async fn send_webrtc_signal(
        &self,
        kind: CallSignalKind,
        payload: &str,
    ) -> Result<(), CoreError> {
        let call = self
            .inner
            .call
            .read()
            .await
            .clone()
            .ok_or_else(|| CoreError::InvalidInput("There is no open call.".to_owned()))?;
        if !matches!(
            kind,
            CallSignalKind::Offer | CallSignalKind::Answer | CallSignalKind::IceCandidate
        ) {
            return Err(CoreError::InvalidInput(
                "Only offer, answer and ice_candidate are WebRTC signals.".to_owned(),
            ));
        }
        self.send_call_signal(CallSignal {
            call_id: call.call_id,
            room_id: call.room_id,
            kind,
            payload: Some(payload.to_owned()),
        })
        .await
    }
}
