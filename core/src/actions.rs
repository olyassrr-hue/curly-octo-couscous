use base64::{engine::general_purpose::STANDARD, Engine as _};
use matrix_sdk::{
    attachment::AttachmentConfig,
    media::{MediaFormat, MediaRequestParameters},
    room::edit::EditedContent,
    ruma::{
        api::client::receipt::create_receipt::v3::ReceiptType,
        events::room::message::{
            MessageType, RoomMessageEventContent, RoomMessageEventContentWithoutRelation,
            TextMessageEventContent,
        },
        EventId, OwnedEventId,
    },
};
use mime::Mime;

use crate::{
    client::MatrixCore, convert::media_source_and_mime, error::CoreError, MAX_MEDIA_FETCH_BYTES,
    MAX_UPLOAD_BYTES,
};

/// Maximum message length accepted from the composer (bytes of UTF-8).
const MAX_MESSAGE_BYTES: usize = 64 * 1024;

fn clean_body(body: &str) -> Result<String, CoreError> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidInput(
            "Write a message before sending.".to_owned(),
        ));
    }
    if trimmed.len() > MAX_MESSAGE_BYTES {
        return Err(CoreError::InvalidInput(
            "The message is too long (limit 64 KB).".to_owned(),
        ));
    }
    Ok(trimmed.to_owned())
}

fn parse_event_id(event_id: &str) -> Result<OwnedEventId, CoreError> {
    let invalid = || CoreError::InvalidInput("That message has no server event id yet.".to_owned());
    let trimmed = event_id.trim();
    // Event ids are opaque, so ask ruma to parse them, but still reject empty,
    // non-`$` or whitespace-containing strings that ruma's opaque grammar allows.
    if trimmed.len() <= 1 || !trimmed.starts_with('$') || trimmed.chars().any(char::is_whitespace) {
        return Err(invalid());
    }
    EventId::parse(trimmed).map_err(|_| invalid())
}

impl MatrixCore {
    /// Send a markdown-formatted text message, optionally as a reply.
    pub async fn send_message(
        &self,
        room_id: &str,
        body: &str,
        reply_to: Option<&str>,
    ) -> Result<(), CoreError> {
        let body = clean_body(body)?;
        let active = self.active().await?;
        let (_, timeline) = self.ensure_timeline(&active, room_id).await?;
        match reply_to {
            Some(event_id) => {
                let content = RoomMessageEventContentWithoutRelation::text_markdown(body);
                timeline
                    .send_reply(content, parse_event_id(event_id)?)
                    .await
                    .map_err(CoreError::other)?;
            }
            None => {
                let content = RoomMessageEventContent::new(MessageType::Text(
                    TextMessageEventContent::markdown(body),
                ));
                timeline
                    .send(content.into())
                    .await
                    .map_err(CoreError::other)?;
            }
        }
        Ok(())
    }

    /// Edit one of our own messages. The timeline applies the `m.replace`
    /// event to the existing item, so the UI updates in place.
    pub async fn edit_message(
        &self,
        room_id: &str,
        event_id: &str,
        body: &str,
    ) -> Result<(), CoreError> {
        let body = clean_body(body)?;
        let event_id = parse_event_id(event_id)?;
        let active = self.active().await?;
        let (_, timeline) = self.ensure_timeline(&active, room_id).await?;

        let items = timeline.items().await;
        let item_id = items
            .iter()
            .filter_map(|item| item.as_event())
            .find(|event| event.event_id() == Some(&event_id) && event.is_editable())
            .map(|event| event.identifier())
            .ok_or_else(|| {
                CoreError::InvalidInput(
                    "This message cannot be edited. Only your own sent messages can be edited."
                        .to_owned(),
                )
            })?;

        timeline
            .edit(
                &item_id,
                EditedContent::RoomMessage(RoomMessageEventContentWithoutRelation::text_markdown(
                    body,
                )),
            )
            .await
            .map_err(CoreError::other)?;
        Ok(())
    }

    /// Upload one file (up to 10 MiB) and send it as a room attachment.
    /// The SDK encrypts the file automatically in encrypted rooms.
    pub async fn send_attachment(
        &self,
        room_id: &str,
        filename: &str,
        mime_type: &str,
        data: Vec<u8>,
    ) -> Result<(), CoreError> {
        let filename = sanitize_filename(filename);
        if filename.is_empty() {
            return Err(CoreError::InvalidInput("The file needs a name.".to_owned()));
        }
        if data.is_empty() {
            return Err(CoreError::InvalidInput(
                "The selected file is empty.".to_owned(),
            ));
        }
        if data.len() > MAX_UPLOAD_BYTES {
            return Err(CoreError::InvalidInput(
                "The file is too large. Relay uploads files up to 10 MB.".to_owned(),
            ));
        }
        let mime = mime_type
            .parse::<Mime>()
            .unwrap_or(mime::APPLICATION_OCTET_STREAM);

        let active = self.active().await?;
        let room = self.room_for(&active, room_id).await?;
        room.send_attachment(filename, &mime, data, AttachmentConfig::new())
            .await?;
        Ok(())
    }

    /// Tell the homeserver whether the user is typing. The server expires the
    /// notice after a few seconds; the UI also sends `false` when sending.
    pub async fn send_typing(&self, room_id: &str, typing: bool) -> Result<(), CoreError> {
        let active = self.active().await?;
        let room = self.room_for(&active, room_id).await?;
        room.typing_notice(typing).await?;
        Ok(())
    }

    /// Mark the room as read up to its latest event.
    pub async fn mark_room_read(&self, room_id: &str) -> Result<(), CoreError> {
        let active = self.active().await?;
        let (_, timeline) = self.ensure_timeline(&active, room_id).await?;
        timeline
            .mark_as_read(ReceiptType::Read)
            .await
            .map_err(CoreError::other)?;
        Ok(())
    }

    /// Download media for an event (decrypting it when needed) and return a
    /// data URL so the webview can preview it without holding access tokens.
    pub async fn get_media(&self, room_id: &str, event_id: &str) -> Result<String, CoreError> {
        let event_id = parse_event_id(event_id)?;
        let active = self.active().await?;
        let (_, timeline) = self.ensure_timeline(&active, room_id).await?;

        let items = timeline.items().await;
        let message = items
            .iter()
            .filter_map(|item| item.as_event())
            .find(|event| event.event_id() == Some(&event_id))
            .and_then(|event| event.content().as_message().cloned())
            .ok_or_else(|| {
                CoreError::InvalidInput("This attachment is not loaded yet. Try again.".to_owned())
            })?;

        let (source, mime) = media_source_and_mime(message.msgtype())
            .ok_or_else(|| CoreError::InvalidInput("This message has no attachment.".to_owned()))?;

        let request = MediaRequestParameters {
            source,
            format: MediaFormat::File,
        };
        let bytes = active
            .client
            .media()
            .get_media_content(&request, true)
            .await?;
        if bytes.len() > MAX_MEDIA_FETCH_BYTES {
            return Err(CoreError::InvalidInput(
                "This media file is too large to load (limit 25 MB).".to_owned(),
            ));
        }

        Ok(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
    }
}

fn sanitize_filename(input: &str) -> String {
    input
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .trim()
        .chars()
        .filter(|ch| !ch.is_control())
        .take(180)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filename_is_stripped_to_basename() {
        assert_eq!(sanitize_filename("../../etc/passwd"), "passwd");
        assert_eq!(sanitize_filename("C:\\Users\\me\\photo.png"), "photo.png");
        assert_eq!(sanitize_filename("  holiday.jpg  "), "holiday.jpg");
    }

    #[test]
    fn message_body_is_validated() {
        assert!(clean_body("  hello  ").unwrap() == "hello");
        assert!(clean_body("   ").is_err());
        assert!(clean_body(&"x".repeat(MAX_MESSAGE_BYTES + 1)).is_err());
    }

    #[test]
    fn event_ids_are_validated() {
        assert!(parse_event_id("$not valid").is_err());
        assert!(parse_event_id("$abc\n").is_ok());
        assert!(parse_event_id("not-an-event").is_err());
        assert!(parse_event_id("$").is_err());
        assert!(parse_event_id("$abc:example.org").is_ok());
    }
}
