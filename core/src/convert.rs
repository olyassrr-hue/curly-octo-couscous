use matrix_sdk::ruma::{
    events::room::{
        message::{
            AudioMessageEventContent, FileMessageEventContent, ImageMessageEventContent,
            MessageType, VideoMessageEventContent,
        },
        MediaSource,
    },
    OwnedUserId, UInt, UserId,
};
use matrix_sdk_ui::timeline::{
    EventSendState, EventTimelineItem, InReplyToDetails, Message as TimelineMessage, MsgLikeKind,
    TimelineDetails, TimelineItem, TimelineItemContent,
};

use crate::model::{Attachment, AttachmentKind, MemberSummary, Message, ReplyPreview, SendState};

/// Convert timeline items into wire messages, newest last.
pub(crate) fn messages_from_items<'a>(
    items: impl IntoIterator<Item = &'a std::sync::Arc<TimelineItem>>,
) -> Vec<Message> {
    items
        .into_iter()
        .filter_map(|item| item.as_event().and_then(timeline_message))
        .collect()
}

fn timeline_message(event: &EventTimelineItem) -> Option<Message> {
    let content = event.content();
    let msg_like = content.as_msglike();

    let (body, is_emote, is_edited, attachment, is_redacted, is_undecryptable) =
        if let Some(message) = content.as_message() {
            let (body, is_emote, attachment) = describe_message(message);
            (
                body,
                is_emote,
                message.is_edited(),
                attachment,
                false,
                false,
            )
        } else if content.is_redacted() {
            (
                "This message was deleted.".to_owned(),
                false,
                false,
                None,
                true,
                false,
            )
        } else if content.is_unable_to_decrypt() {
            (
                "This message cannot be decrypted on this device.".to_owned(),
                false,
                false,
                None,
                false,
                true,
            )
        } else {
            // Membership, profile and other state changes are not part of the
            // MVP message stream.
            return None;
        };

    let reply_to = msg_like
        .and_then(|msg| msg.in_reply_to.as_ref())
        .map(reply_preview);

    let event_id = event.event_id().map(ToString::to_string);
    let id = event_id.clone().unwrap_or_else(|| {
        let txn = event
            .transaction_id()
            .map(|txn| txn.as_str())
            .unwrap_or("pending");
        format!("local:{txn}")
    });

    let sender = event.sender();
    let sender_name = profile_name(event.sender_profile()).unwrap_or_else(|| localpart(sender));

    Some(Message {
        id,
        event_id,
        sender_id: sender.to_string(),
        sender_name,
        body,
        is_emote,
        is_edited,
        is_own: event.is_own(),
        timestamp_ms: event.timestamp().0.into(),
        reply_to,
        attachment,
        send_state: send_state(event),
        is_redacted,
        is_undecryptable,
    })
}

fn send_state(event: &EventTimelineItem) -> SendState {
    match event.send_state() {
        None => SendState::Sent,
        Some(EventSendState::NotSentYet { .. }) => SendState::Sending,
        Some(EventSendState::SendingFailed { .. }) => SendState::Failed,
        Some(EventSendState::Sent { .. }) => SendState::Sent,
    }
}

fn describe_message(message: &TimelineMessage) -> (String, bool, Option<Attachment>) {
    match message.msgtype() {
        MessageType::Text(content) => (content.body.clone(), false, None),
        MessageType::Notice(content) => (content.body.clone(), false, None),
        MessageType::Emote(content) => (content.body.clone(), true, None),
        MessageType::Image(content) => {
            let (body, attachment) = image_attachment(content);
            (body, false, Some(attachment))
        }
        MessageType::File(content) => {
            let (body, attachment) = file_attachment(content);
            (body, false, Some(attachment))
        }
        MessageType::Audio(content) => {
            let (body, attachment) = audio_attachment(content);
            (body, false, Some(attachment))
        }
        MessageType::Video(content) => {
            let (body, attachment) = video_attachment(content);
            (body, false, Some(attachment))
        }
        _ => (message.body().to_owned(), false, None),
    }
}

fn caption(body: &str, filename: &str) -> String {
    if body.trim() == filename.trim() {
        String::new()
    } else {
        body.to_owned()
    }
}

fn image_attachment(content: &ImageMessageEventContent) -> (String, Attachment) {
    let filename = content.filename().to_owned();
    let info = content.info.as_deref();
    let attachment = Attachment {
        kind: AttachmentKind::Image,
        filename: filename.clone(),
        mime: info.and_then(|i| i.mimetype.clone()),
        size: info.and_then(|i| i.size.map(uint_to_u64)),
        width: info.and_then(|i| i.width.map(uint_to_u64)),
        height: info.and_then(|i| i.height.map(uint_to_u64)),
    };
    (caption(&content.body, &filename), attachment)
}

fn file_attachment(content: &FileMessageEventContent) -> (String, Attachment) {
    let filename = content.filename().to_owned();
    let info = content.info.as_deref();
    let attachment = Attachment {
        kind: AttachmentKind::File,
        filename: filename.clone(),
        mime: info.and_then(|i| i.mimetype.clone()),
        size: info.and_then(|i| i.size.map(uint_to_u64)),
        width: None,
        height: None,
    };
    (caption(&content.body, &filename), attachment)
}

fn audio_attachment(content: &AudioMessageEventContent) -> (String, Attachment) {
    let filename = content.filename().to_owned();
    let info = content.info.as_deref();
    let attachment = Attachment {
        kind: AttachmentKind::Audio,
        filename: filename.clone(),
        mime: info.and_then(|i| i.mimetype.clone()),
        size: info.and_then(|i| i.size.map(uint_to_u64)),
        width: None,
        height: None,
    };
    (caption(&content.body, &filename), attachment)
}

fn video_attachment(content: &VideoMessageEventContent) -> (String, Attachment) {
    let filename = content.filename().to_owned();
    let info = content.info.as_deref();
    let attachment = Attachment {
        kind: AttachmentKind::Video,
        filename: filename.clone(),
        mime: info.and_then(|i| i.mimetype.clone()),
        size: info.and_then(|i| i.size.map(uint_to_u64)),
        width: info.and_then(|i| i.width.map(uint_to_u64)),
        height: info.and_then(|i| i.height.map(uint_to_u64)),
    };
    (caption(&content.body, &filename), attachment)
}

fn uint_to_u64(value: UInt) -> u64 {
    value.into()
}

/// Extract the downloadable source and MIME type from a message type.
pub(crate) fn media_source_and_mime(msgtype: &MessageType) -> Option<(MediaSource, String)> {
    match msgtype {
        MessageType::Image(content) => Some((
            content.source.clone(),
            content
                .info
                .as_deref()
                .and_then(|i| i.mimetype.clone())
                .unwrap_or_else(|| "image/jpeg".to_owned()),
        )),
        MessageType::Video(content) => Some((
            content.source.clone(),
            content
                .info
                .as_deref()
                .and_then(|i| i.mimetype.clone())
                .unwrap_or_else(|| "video/mp4".to_owned()),
        )),
        MessageType::Audio(content) => Some((
            content.source.clone(),
            content
                .info
                .as_deref()
                .and_then(|i| i.mimetype.clone())
                .unwrap_or_else(|| "audio/mpeg".to_owned()),
        )),
        MessageType::File(content) => Some((
            content.source.clone(),
            content
                .info
                .as_deref()
                .and_then(|i| i.mimetype.clone())
                .unwrap_or_else(|| "application/octet-stream".to_owned()),
        )),
        _ => None,
    }
}

fn reply_preview(reply: &InReplyToDetails) -> ReplyPreview {
    match &reply.event {
        TimelineDetails::Ready(embedded) => ReplyPreview {
            event_id: reply.event_id.to_string(),
            sender_name: profile_name(&embedded.sender_profile)
                .unwrap_or_else(|| localpart(&embedded.sender)),
            body: content_preview(&embedded.content),
            attachment_kind: attachment_kind(&embedded.content),
        },
        _ => ReplyPreview {
            event_id: reply.event_id.to_string(),
            sender_name: "Unknown sender".to_owned(),
            body: "Original message is not loaded yet.".to_owned(),
            attachment_kind: None,
        },
    }
}

fn attachment_kind(content: &TimelineItemContent) -> Option<AttachmentKind> {
    let message = content.as_message()?;
    match message.msgtype() {
        MessageType::Image(_) => Some(AttachmentKind::Image),
        MessageType::Video(_) => Some(AttachmentKind::Video),
        MessageType::Audio(_) => Some(AttachmentKind::Audio),
        MessageType::File(_) => Some(AttachmentKind::File),
        _ => None,
    }
}

fn content_preview(content: &TimelineItemContent) -> String {
    if let Some(message) = content.as_message() {
        return truncate(&single_line(message.body()), 140);
    }
    if content.is_redacted() {
        return "This message was deleted.".to_owned();
    }
    if content.is_unable_to_decrypt() {
        return "Encrypted message".to_owned();
    }
    "Room update".to_owned()
}

/// Short preview used by the room list.
pub(crate) fn preview_from_content(content: &TimelineItemContent) -> String {
    match &content.as_msglike().map(|msg| &msg.kind) {
        Some(MsgLikeKind::Redacted) => "Message deleted".to_owned(),
        Some(MsgLikeKind::UnableToDecrypt(_)) => "Encrypted message".to_owned(),
        _ => content_preview(content),
    }
}

pub(crate) fn profile_name(
    details: &TimelineDetails<matrix_sdk_ui::timeline::Profile>,
) -> Option<String> {
    match details {
        TimelineDetails::Ready(profile) => profile
            .display_name
            .clone()
            .filter(|name| !name.trim().is_empty()),
        _ => None,
    }
}

pub(crate) fn localpart(user_id: &UserId) -> String {
    user_id.localpart().to_owned()
}

pub(crate) fn typing_member(user_id: &OwnedUserId, display_name: Option<String>) -> MemberSummary {
    MemberSummary {
        user_id: user_id.to_string(),
        display_name: display_name.unwrap_or_else(|| localpart(user_id)),
        avatar_url: None,
        is_own: false,
    }
}

pub(crate) fn single_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn truncate(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let shortened: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{shortened}…")
    } else {
        shortened
    }
}
