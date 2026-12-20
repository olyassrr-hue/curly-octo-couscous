import {
  useRef,
  useState,
  type ChangeEvent,
  type FormEvent,
  type KeyboardEvent,
} from "react";

import { MAX_UPLOAD_BYTES, errorText } from "../api";
import { PaperclipIcon, SendIcon } from "./Icons";

interface ComposerProps {
  roomName: string;
  onSend: (body: string) => Promise<void>;
  onUpload: (file: File) => Promise<void>;
  onError: (text: string) => void;
}

const ACCEPTED = "image/jpeg,image/png,image/webp,image/gif,audio/*";

export default function Composer({ roomName, onSend, onUpload, onError }: ComposerProps) {
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [uploading, setUploading] = useState(false);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const fileRef = useRef<HTMLInputElement>(null);

  async function submit() {
    const body = text.trim();
    if (!body || busy || uploading) return;
    setBusy(true);
    try {
      await onSend(body);
      setText("");
      inputRef.current?.focus();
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
      onError("That file is too big. Keep it under 25 MB.");
      return;
    }
    setUploading(true);
    try {
      await onUpload(file);
    } catch (uploadError) {
      onError(errorText(uploadError));
    } finally {
      setUploading(false);
    }
  }

  const canSend = text.trim().length > 0 && !busy && !uploading;

  return (
    <form className="relay-composer" onSubmit={handleSubmit}>
      {uploading ? (
        <div className="relay-uploading" role="status">
          <span className="spinner spinner-small" /> Sending file…
        </div>
      ) : null}
      <div className="relay-composer-row">
        <button
          type="button"
          className="icon-btn composer-btn"
          onClick={() => fileRef.current?.click()}
          disabled={busy || uploading}
          title="Send a picture or a voice note (max 25 MB)"
          aria-label="Send a file"
        >
          <PaperclipIcon size={19} />
        </button>
        <input
          ref={fileRef}
          className="visually-hidden"
          type="file"
          accept={ACCEPTED}
          tabIndex={-1}
          onChange={(event) => void handleFile(event)}
        />
        <textarea
          ref={inputRef}
          className="relay-composer-input"
          value={text}
          onChange={(event) => setText(event.target.value)}
          onKeyDown={handleKeyDown}
          placeholder={`Message #${roomName}`}
          rows={1}
          disabled={busy || uploading}
          aria-label="Message"
        />
        <button
          type="submit"
          className="send-btn"
          disabled={!canSend}
          title="Send message"
          aria-label="Send message"
        >
          {busy ? <span className="spinner spinner-small" /> : <SendIcon size={19} />}
        </button>
      </div>
      <span className="relay-composer-hint">Enter sends · Shift+Enter adds a new line</span>
    </form>
  );
}
