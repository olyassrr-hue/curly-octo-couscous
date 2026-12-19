import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type ChangeEvent,
  type FormEvent,
  type KeyboardEvent,
} from "react";

import { errorText } from "../api";
import type { Message as ChatMessage } from "../types";
import { MAX_UPLOAD_BYTES } from "../utils";
import {
  CloseIcon,
  EditIcon,
  PaperclipIcon,
  ReplyIcon,
  SendIcon,
  SmileIcon,
} from "./Icons";

const EMOJIS = [
  "😀", "😄", "😂", "🤣", "😊", "😉", "😍", "🥰",
  "😎", "🤔", "🙃", "😅", "😭", "😤", "😡", "🥳",
  "🤯", "😴", "🤗", "🙌", "👏", "👍", "👎", "👌",
  "✌️", "🤝", "🙏", "💪", "❤️", "🧡", "💛", "💚",
  "💙", "💜", "🔥", "✨", "🎉", "🎊", "🚀", "🌟",
  "💯", "✅", "❌", "⚠️", "👀", "💡", "☕", "🍕",
];

interface ComposerProps {
  roomName: string;
  disabled: boolean;
  replyTo: ChatMessage | null;
  editing: ChatMessage | null;
  onCancelReply: () => void;
  onCancelEdit: () => void;
  onSend: (body: string) => Promise<void>;
  onUpload: (file: File) => Promise<void>;
  onTyping: () => void;
  onStopTyping: () => void;
  onError: (text: string) => void;
}

function previewText(message: ChatMessage): string {
  const raw = message.body || message.attachment?.filename || "Attachment";
  const single = raw.replace(/\s+/g, " ").trim();
  return single.length > 90 ? `${single.slice(0, 90)}…` : single;
}

export default function Composer({
  roomName,
  disabled,
  replyTo,
  editing,
  onCancelReply,
  onCancelEdit,
  onSend,
  onUpload,
  onTyping,
  onStopTyping,
  onError,
}: ComposerProps) {
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [uploading, setUploading] = useState(false);
  const [emojiOpen, setEmojiOpen] = useState(false);

  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const fileRef = useRef<HTMLInputElement>(null);
  const emojiPanelRef = useRef<HTMLDivElement>(null);
  const previousEditingId = useRef<string | null>(null);

  const resizeTextarea = useCallback(() => {
    const element = textareaRef.current;
    if (!element) return;
    element.style.height = "auto";
    element.style.height = `${Math.min(element.scrollHeight, 168)}px`;
  }, []);

  useEffect(() => {
    resizeTextarea();
  }, [text, resizeTextarea]);

  // Load the message text when editing starts, and clear it when editing ends.
  useEffect(() => {
    const currentId = editing?.id ?? null;
    const previousId = previousEditingId.current;
    previousEditingId.current = currentId;

    if (editing) {
      setText(editing.body);
      setEmojiOpen(false);
      requestAnimationFrame(() => {
        const element = textareaRef.current;
        if (!element) return;
        element.focus();
        element.setSelectionRange(element.value.length, element.value.length);
      });
    } else if (previousId !== null) {
      setText("");
    }
  }, [editing]);

  useEffect(() => {
    if (replyTo) {
      setEmojiOpen(false);
      textareaRef.current?.focus();
    }
  }, [replyTo]);

  // Close the emoji panel when clicking elsewhere.
  useEffect(() => {
    if (!emojiOpen) return;
    function handlePointerDown(event: PointerEvent) {
      const target = event.target as Node | null;
      if (target && emojiPanelRef.current && !emojiPanelRef.current.contains(target)) {
        setEmojiOpen(false);
      }
    }
    document.addEventListener("pointerdown", handlePointerDown);
    return () => document.removeEventListener("pointerdown", handlePointerDown);
  }, [emojiOpen]);

  const canAttach = !disabled && !busy && !uploading && !editing;
  const canSend = !disabled && !busy && !uploading && text.trim().length > 0;
  const inputPlaceholder = editing ? "Edit your message…" : `Message ${roomName}`;

  function insertIntoText(insert: string, prefix: string, suffix: string) {
    const element = textareaRef.current;
    const focused = document.activeElement === element;
    const start = focused && element ? element.selectionStart ?? text.length : text.length;
    const end = focused && element ? element.selectionEnd ?? text.length : text.length;
    const selected = text.slice(start, end);
    const inner = selected || insert;
    const next = text.slice(0, start) + prefix + inner + suffix + text.slice(end);
    setText(next);
    requestAnimationFrame(() => {
      const target = textareaRef.current;
      if (!target) return;
      target.focus();
      const cursorStart = start + prefix.length;
      target.setSelectionRange(cursorStart, cursorStart + inner.length);
    });
    if (next.trim().length > 0) onTyping();
  }

  function applyEmoji(emoji: string) {
    insertIntoText(emoji, "", "");
  }

  function wrapSelection(marker: string, placeholder: string) {
    insertIntoText(placeholder, marker, marker);
  }

  function handleTextChange(event: ChangeEvent<HTMLTextAreaElement>) {
    const value = event.target.value;
    setText(value);
    if (value.trim().length > 0) onTyping();
    else onStopTyping();
  }

  async function submit() {
    const body = text.trim();
    if (!body || disabled || busy || uploading) return;
    setBusy(true);
    try {
      await onSend(body);
      setText("");
      setEmojiOpen(false);
      onStopTyping();
      requestAnimationFrame(() => textareaRef.current?.focus());
    } catch (sendError) {
      onError(errorText(sendError));
    } finally {
      setBusy(false);
    }
  }

  function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    void submit();
  }

  function handleKeyDown(event: KeyboardEvent<HTMLTextAreaElement>) {
    if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) {
      event.preventDefault();
      void submit();
    } else if (event.key === "Escape") {
      if (editing) onCancelEdit();
      else if (replyTo) onCancelReply();
    }
  }

  async function handleFile(event: ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) return;
    if (file.size === 0) {
      onError("The selected file is empty.");
      return;
    }
    if (file.size > MAX_UPLOAD_BYTES) {
      onError("The file is too large. Relay uploads files up to 10 MB.");
      return;
    }
    setEmojiOpen(false);
    setUploading(true);
    try {
      await onUpload(file);
    } catch (uploadError) {
      onError(errorText(uploadError));
    } finally {
      setUploading(false);
    }
  }

  return (
    <div className="composer-wrap">
      {emojiOpen ? (
        <div
          className="emoji-panel"
          ref={emojiPanelRef}
          role="dialog"
          aria-label="Emoji picker"
        >
          <div className="emoji-panel-head">
            <span>Emoji</span>
            <button
              type="button"
              className="icon-btn icon-btn-small"
              onClick={() => setEmojiOpen(false)}
              aria-label="Close emoji picker"
            >
              <CloseIcon size={15} />
            </button>
          </div>
          <div className="emoji-grid">
            {EMOJIS.map((emoji) => (
              <button
                key={emoji}
                type="button"
                className="emoji-btn"
                onClick={() => applyEmoji(emoji)}
                aria-label={`Insert ${emoji}`}
              >
                {emoji}
              </button>
            ))}
          </div>
        </div>
      ) : null}

      <form className="composer" onSubmit={handleSubmit}>
        {editing ? (
          <div className="composer-context editing">
            <EditIcon size={15} />
            <div className="context-text">
              <span className="context-title">Editing message</span>
              <span className="context-preview">{previewText(editing)}</span>
            </div>
            <button
              type="button"
              className="icon-btn icon-btn-small"
              onClick={onCancelEdit}
              aria-label="Cancel edit"
              title="Cancel edit"
            >
              <CloseIcon size={15} />
            </button>
          </div>
        ) : replyTo ? (
          <div className="composer-context">
            <ReplyIcon size={15} />
            <div className="context-text">
              <span className="context-title">Replying to {replyTo.senderName}</span>
              <span className="context-preview">{previewText(replyTo)}</span>
            </div>
            <button
              type="button"
              className="icon-btn icon-btn-small"
              onClick={onCancelReply}
              aria-label="Cancel reply"
              title="Cancel reply"
            >
              <CloseIcon size={15} />
            </button>
          </div>
        ) : null}

        {uploading ? (
          <div className="upload-progress" role="status">
            <span className="spinner spinner-small" />
            Uploading file…
          </div>
        ) : null}

        <div className="composer-row">
          <textarea
            ref={textareaRef}
            className="composer-input"
            value={text}
            onChange={handleTextChange}
            onKeyDown={handleKeyDown}
            placeholder={inputPlaceholder}
            rows={1}
            disabled={disabled || busy}
            aria-label={editing ? "Edit message" : "Message"}
            autoCapitalize="sentences"
            autoCorrect="on"
          />

          <div className="composer-toolbar">
            <div className="composer-tools">
              <button
                type="button"
                className="icon-btn composer-btn"
                onClick={() => fileRef.current?.click()}
                disabled={!canAttach}
                title={editing ? "Finish editing to attach a file" : "Attach a file (max 10 MB)"}
                aria-label="Attach a file"
              >
                <PaperclipIcon size={19} />
              </button>
              <input
                ref={fileRef}
                type="file"
                className="visually-hidden"
                onChange={(event) => void handleFile(event)}
                tabIndex={-1}
              />
              <button
                type="button"
                className={`icon-btn composer-btn ${emojiOpen ? "active" : ""}`}
                onClick={() => setEmojiOpen((open) => !open)}
                disabled={disabled || busy}
                title="Emoji"
                aria-label="Emoji picker"
                aria-expanded={emojiOpen}
              >
                <SmileIcon size={19} />
              </button>
              <span className="toolbar-divider" aria-hidden="true" />
              <button
                type="button"
                className="fmt-btn"
                onClick={() => wrapSelection("**", "bold text")}
                disabled={disabled || busy || uploading}
                title="Bold"
                aria-label="Bold"
              >
                B
              </button>
              <button
                type="button"
                className="fmt-btn fmt-italic"
                onClick={() => wrapSelection("_", "italic text")}
                disabled={disabled || busy || uploading}
                title="Italic"
                aria-label="Italic"
              >
                I
              </button>
              <button
                type="button"
                className="fmt-btn fmt-code"
                onClick={() => wrapSelection("`", "code")}
                disabled={disabled || busy || uploading}
                title="Inline code"
                aria-label="Inline code"
              >
                {"</>"}
              </button>
            </div>

            <div className="composer-send-wrap">
              <span className="composer-hint">Enter to send · Shift+Enter for a new line</span>
              <button
                type="submit"
                className="send-btn"
                disabled={!canSend}
                title={editing ? "Save edit" : "Send message"}
                aria-label={editing ? "Save edit" : "Send message"}
              >
                {busy ? <span className="spinner spinner-small" /> : <SendIcon size={19} />}
              </button>
            </div>
          </div>
        </div>
      </form>
    </div>
  );
}
