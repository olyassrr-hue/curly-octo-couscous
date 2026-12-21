import { useEffect, useRef, useState, type CSSProperties } from "react";

import { errorText, fetchMedia, forgetMedia } from "../api";
import type { Attachment, Message as ChatMessage } from "../types";
import {
  avatarHue,
  formatBytes,
  formatFullTime,
  formatTime,
} from "../utils";
import Avatar from "./Avatar";
import {
  AudioIcon,
  CloseIcon,
  DownloadIcon,
  EditIcon,
  FileIcon,
  ImageIcon,
  ReplyIcon,
  VideoIcon,
} from "./Icons";
import Markdown from "./Markdown";

interface MessageItemProps {
  message: ChatMessage;
  grouped: boolean;
  roomId: string;
  onReply: (message: ChatMessage) => void;
  onEdit: (message: ChatMessage) => void;
  onError: (text: string) => void;
}

function attachmentLabel(attachment: Attachment): string {
  switch (attachment.kind) {
    case "image":
      return "Image";
    case "video":
      return "Video";
    case "audio":
      return "Audio";
    default:
      return "File";
  }
}

export default function MessageItem({
  message,
  grouped,
  roomId,
  onReply,
  onEdit,
  onError,
}: MessageItemProps) {
  const authorStyle: CSSProperties = {
    color: message.isOwn
      ? "var(--accent-soft)"
      : `hsl(${avatarHue(message.senderId)} 72% 74%)`,
  };
  const canReply = Boolean(message.eventId) && !message.isRedacted && !message.isUndecryptable;
  const canEdit = canReply && message.isOwn && message.sendState === "sent";

  return (
    <article
      className={`message ${grouped ? "grouped" : ""} ${message.isOwn ? "own" : ""} ${
        message.sendState === "failed" ? "failed" : ""
      }`}
      aria-label={`${message.senderName} at ${formatTime(message.timestampMs)}`}
    >
      {!grouped ? (
        <div className="msg-gutter">
          <Avatar name={message.senderName} seed={message.senderId} size="md" />
        </div>
      ) : (
        <div className="msg-gutter msg-gutter-time" aria-hidden="true">
          <span>{formatTime(message.timestampMs)}</span>
        </div>
      )}

      <div className="msg-main">
        {!grouped ? (
          <div className="msg-head">
            <span className="msg-author" style={authorStyle}>
              {message.senderName}
            </span>
            {message.isOwn ? <span className="chip-you">you</span> : null}
            <span className="msg-time" title={formatFullTime(message.timestampMs)}>
              {formatTime(message.timestampMs)}
            </span>
            {message.isEdited ? <span className="edited-tag">(edited)</span> : null}
            {message.sendState === "sending" ? (
              <span className="send-state sending">Sending…</span>
            ) : null}
            {message.sendState === "failed" ? (
              <span className="send-state failed">Not delivered</span>
            ) : null}
          </div>
        ) : (
          <div className="grouped-meta">
            {formatTime(message.timestampMs)}
            {message.isEdited ? " (edited)" : ""}
            {message.sendState === "sending" ? " · Sending…" : ""}
            {message.sendState === "failed" ? " · Not delivered" : ""}
          </div>
        )}

        {message.replyTo ? (
          <div className="reply-bar" title={`Replying to ${message.replyTo.senderName}`}>
            <ReplyIcon size={13} />
            <span className="reply-name">{message.replyTo.senderName}</span>
            <span className="reply-text">
              {message.replyTo.body ||
                (message.replyTo.attachmentKind
                  ? `${message.replyTo.attachmentKind} attachment`
                  : "Message")}
            </span>
          </div>
        ) : null}

        {message.isRedacted || message.isUndecryptable ? (
          <div className="msg-system-note">{message.body}</div>
        ) : message.isEmote ? (
          <div className="msg-text msg-emote">
            <span className="msg-author-inline" style={authorStyle}>
              {message.senderName}
            </span>{" "}
            <span className="msg-emote-body">
              <Markdown text={message.body} />
            </span>
          </div>
        ) : message.body ? (
          <div className="msg-text">
            <Markdown text={message.body} />
          </div>
        ) : null}

        {message.attachment && !message.isRedacted && !message.isUndecryptable ? (
          <AttachmentView roomId={roomId} message={message} onError={onError} />
        ) : null}

        <div className="msg-actions">
          {canReply ? (
            <button
              type="button"
              className="msg-action-btn"
              onClick={() => onReply(message)}
              title="Reply"
              aria-label={`Reply to ${message.senderName}`}
            >
              <ReplyIcon size={16} />
            </button>
          ) : null}
          {canEdit ? (
            <button
              type="button"
              className="msg-action-btn"
              onClick={() => onEdit(message)}
              title="Edit message"
              aria-label="Edit message"
            >
              <EditIcon size={16} />
            </button>
          ) : null}
        </div>
      </div>
    </article>
  );
}

interface AttachmentViewProps {
  roomId: string;
  message: ChatMessage;
  onError: (text: string) => void;
}

/** True once the element has come within a screenful of the visible area. */
function useNearViewport<T extends Element>(): [React.RefObject<T | null>, boolean] {
  const ref = useRef<T | null>(null);
  const [near, setNear] = useState(false);
  useEffect(() => {
    if (near) return;
    const element = ref.current;
    if (!element) return;
    if (typeof IntersectionObserver === "undefined") {
      setNear(true);
      return;
    }
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          setNear(true);
          observer.disconnect();
        }
      },
      { rootMargin: "400px" },
    );
    observer.observe(element);
    return () => observer.disconnect();
  }, [near]);
  return [ref, near];
}

/** Pictures bigger than this wait for a tap instead of loading by themselves. */
const AUTO_LOAD_IMAGE_BYTES = 8 * 1024 * 1024;

function AttachmentView(props: AttachmentViewProps) {
  const [ref, near] = useNearViewport<HTMLDivElement>();
  return (
    <div ref={ref} className="attachment-slot">
      <AttachmentBody {...props} near={near} />
    </div>
  );
}

function AttachmentBody({
  roomId,
  message,
  onError,
  near,
}: AttachmentViewProps & { near: boolean }) {
  const attachment = message.attachment as Attachment;
  const eventId = message.eventId;
  const isImage = attachment.kind === "image";
  // Images and voice memos load by themselves; big video and audio wait for a tap.
  // Nothing loads before it is near the screen, and huge pictures wait for a tap.
  const autoLoad =
    near &&
    ((isImage && (attachment.size ?? 0) <= AUTO_LOAD_IMAGE_BYTES) ||
      (attachment.kind === "audio" &&
        (attachment.filename.startsWith("voice-memo") ||
          (attachment.size ?? Number.POSITIVE_INFINITY) <= 2 * 1024 * 1024)));

  const [url, setUrl] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [lightboxOpen, setLightboxOpen] = useState(false);

  // Images load automatically so they appear inline. Video, audio and files
  // load on demand to keep large media off the wire until requested.
  useEffect(() => {
    let cancelled = false;
    setUrl(null);
    setError(null);
    setLightboxOpen(false);
    if (!eventId || !autoLoad) {
      setLoading(false);
      return;
    }
    setLoading(true);
    fetchMedia(roomId, eventId, attachment.mime)
      .then((dataUrl) => {
        if (!cancelled) setUrl(dataUrl);
      })
      .catch((loadError: unknown) => {
        if (!cancelled) setError(errorText(loadError));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [roomId, eventId, autoLoad]);

  /** The picture arrived but could not be drawn: drop it and offer a retry. */
  function pictureFailed() {
    if (eventId) forgetMedia(roomId, eventId);
    setUrl(null);
    setLightboxOpen(false);
    setError("Picture did not load.");
  }

  async function load(): Promise<string | null> {
    if (!eventId) {
      setError("The attachment is still sending.");
      return null;
    }
    setLoading(true);
    setError(null);
    try {
      const dataUrl = await fetchMedia(roomId, eventId, attachment.mime);
      setUrl(dataUrl);
      return dataUrl;
    } catch (loadError) {
      const text = errorText(loadError);
      setError(text);
      onError(text);
      return null;
    } finally {
      setLoading(false);
    }
  }

  async function handleDownload() {
    const dataUrl = url ?? (await load());
    if (!dataUrl) return;
    const anchor = document.createElement("a");
    anchor.href = dataUrl;
    anchor.download = attachment.filename || "download";
    document.body.appendChild(anchor);
    anchor.click();
    anchor.remove();
  }

  const meta = [attachmentLabel(attachment), formatBytes(attachment.size)]
    .filter(Boolean)
    .join(" · ");

  if (isImage) {
    if (url) {
      return (
        <div className="attachment-image-wrap">
          <button
            type="button"
            className="image-preview"
            onClick={() => setLightboxOpen(true)}
            aria-label={`Open image ${attachment.filename}`}
          >
            <img
              src={url}
              alt={attachment.filename}
              loading="lazy"
              decoding="async"
              onError={pictureFailed}
            />
          </button>
          <div className="attachment-caption">
            <ImageIcon size={14} />
            <span className="attachment-caption-name">{attachment.filename}</span>
            {attachment.size !== null ? (
              <span className="attachment-caption-meta">{formatBytes(attachment.size)}</span>
            ) : null}
            <button type="button" className="link-btn" onClick={() => void handleDownload()}>
              Download
            </button>
          </div>
          {lightboxOpen ? (
            <div
              className="lightbox"
              role="dialog"
              aria-modal="true"
              aria-label={`Image preview: ${attachment.filename}`}
              onClick={() => setLightboxOpen(false)}
            >
              <button
                type="button"
                className="lightbox-close"
                onClick={() => setLightboxOpen(false)}
                aria-label="Close image preview"
              >
                <CloseIcon size={22} />
              </button>
              <img
                src={url}
                alt={attachment.filename}
                decoding="async"
                onClick={(event) => event.stopPropagation()}
                onError={pictureFailed}
              />
            </div>
          ) : null}
        </div>
      );
    }
    return (
      <AttachmentCard
        icon={<ImageIcon size={22} />}
        filename={attachment.filename}
        meta={error ? `${meta} · ${error}` : loading ? "Loading picture…" : meta}
        actionLabel={loading ? "Loading…" : error ? "Try again" : "Show picture"}
        disabled={loading || !eventId}
        onAction={() => void load()}
        isError={Boolean(error)}
      />
    );
  }

  if (attachment.kind === "video") {
    if (url) {
      return (
        <div className="attachment-media-wrap">
          <video className="video-preview" controls preload="metadata" src={url} />
        </div>
      );
    }
    return (
      <AttachmentCard
        icon={<VideoIcon size={22} />}
        filename={attachment.filename}
        meta={error ? `${meta} · ${error}` : loading ? "Loading video…" : meta}
        actionLabel={loading ? "Loading…" : "Load video"}
        disabled={loading || !eventId}
        onAction={() => void load()}
        isError={Boolean(error)}
      />
    );
  }

  if (attachment.kind === "audio") {
    if (url) {
      return (
        <div className="attachment-media-wrap">
          <audio className="audio-preview" controls preload="metadata" src={url} />
          <div className="attachment-caption">
            <AudioIcon size={14} />
            <span className="attachment-caption-name">{attachment.filename}</span>
            <button type="button" className="link-btn" onClick={() => void handleDownload()}>
              Download
            </button>
          </div>
        </div>
      );
    }
    return (
      <AttachmentCard
        icon={<AudioIcon size={22} />}
        filename={attachment.filename}
        meta={error ? `${meta} · ${error}` : loading ? "Loading audio…" : meta}
        actionLabel={loading ? "Loading…" : "Load audio"}
        disabled={loading || !eventId}
        onAction={() => void load()}
        isError={Boolean(error)}
      />
    );
  }

  return (
    <AttachmentCard
      icon={<FileIcon size={22} />}
      filename={attachment.filename}
      meta={error ? `${meta} · ${error}` : loading ? "Preparing download…" : meta}
      actionLabel={loading ? "Loading…" : "Download"}
      disabled={loading || !eventId}
      onAction={() => void handleDownload()}
      isError={Boolean(error)}
    />
  );
}

interface AttachmentCardProps {
  icon: React.ReactNode;
  filename: string;
  meta: string;
  actionLabel: string;
  disabled: boolean;
  onAction: () => void;
  isError: boolean;
}

function AttachmentCard({
  icon,
  filename,
  meta,
  actionLabel,
  disabled,
  onAction,
  isError,
}: AttachmentCardProps) {
  return (
    <div className={`attachment-card ${isError ? "has-error" : ""}`}>
      <div className="attachment-icon">{icon}</div>
      <div className="attachment-info">
        <span className="attachment-name" title={filename}>
          {filename}
        </span>
        <span className="attachment-meta">{meta}</span>
      </div>
      <button
        type="button"
        className="btn btn-secondary btn-small"
        onClick={onAction}
        disabled={disabled}
      >
        {!disabled ? <DownloadIcon size={14} /> : null}
        {actionLabel}
      </button>
    </div>
  );
}
