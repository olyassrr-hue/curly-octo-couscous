import { useEffect, useState } from "react";

import { mediaUrl } from "../api";
import type { Message } from "../types";
import { durationText, formatTime } from "../utils";
import Avatar from "./Avatar";

interface MessageItemProps {
  message: Message;
  own: boolean;
  onRetry: () => void;
}

/// One line in the stream: words, a picture, a voice note, or a picture with a
/// caption.
export default function MessageItem({ message, own, onRetry }: MessageItemProps) {
  const [link, setLink] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let cancelled = false;
    setLink(null);
    setFailed(false);
    if (!message.mediaPath) return undefined;
    mediaUrl(message.mediaPath)
      .then((url) => {
        if (!cancelled) setLink(url);
      })
      .catch(() => {
        if (!cancelled) setFailed(true);
      });
    return () => {
      cancelled = true;
    };
  }, [message.mediaPath]);

  return (
    <div className={`relay-message ${own ? "own" : ""}`}>
      <Avatar name={message.authorName} seed={message.authorId} size="sm" />
      <div className="relay-message-body">
        <div className="relay-message-head">
          <span className="relay-message-name">{message.authorName}</span>
          <span className="relay-message-time">{formatTime(message.createdAt)}</span>
          {message.sendState === "sending" ? (
            <span className="relay-message-state">Sending…</span>
          ) : null}
          {message.sendState === "failed" ? (
            <button type="button" className="link-button danger" onClick={onRetry}>
              Retry
            </button>
          ) : null}
        </div>

        {message.mediaKind === "image" && message.mediaPath ? (
          failed ? (
            <span className="relay-media-note">Picture did not load.</span>
          ) : link ? (
            <a href={link} target="_blank" rel="noreferrer">
              <img className="relay-image" src={link} alt="Shared picture" loading="lazy" />
            </a>
          ) : (
            <span className="relay-media-note">Loading picture…</span>
          )
        ) : null}

        {message.mediaKind === "audio" && message.mediaPath ? (
          <div className="relay-voice">
            {failed ? (
              <span className="relay-media-note">Voice note did not load.</span>
            ) : link ? (
              <audio controls preload="none" src={link} />
            ) : (
              <span className="relay-media-note">Loading voice note…</span>
            )}
            <span className="relay-voice-length">{durationText(message.mediaDurationMs)}</span>
          </div>
        ) : null}

        {message.body ? <p className="relay-message-text">{message.body}</p> : null}
      </div>
    </div>
  );
}
