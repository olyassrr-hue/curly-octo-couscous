import { useState, type FormEvent } from "react";

import { errorText } from "../api";
import type { RoomSummary } from "../types";
import { roomPreview } from "../utils";
import { HashIcon, LockIcon } from "./Icons";

interface RoomListProps {
  rooms: RoomSummary[];
  activeRoomId: string | null;
  onSelectRoom: (roomId: string) => void;
  onCreateRoom: (name: string, topic: string, isPrivate: boolean) => Promise<void>;
  onJoinRoom: (code: string) => Promise<void>;
  onError: (text: string) => void;
}

export default function RoomList({
  rooms,
  activeRoomId,
  onSelectRoom,
  onCreateRoom,
  onJoinRoom,
  onError,
}: RoomListProps) {
  const [formOpen, setFormOpen] = useState(false);
  const [name, setName] = useState("");
  const [topic, setTopic] = useState("");
  const [isPrivate, setIsPrivate] = useState(true);
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);

  async function create(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy || name.trim().length === 0) return;
    setBusy(true);
    try {
      await onCreateRoom(name.trim(), topic.trim(), isPrivate);
      setName("");
      setTopic("");
      setFormOpen(false);
    } catch (createError) {
      onError(errorText(createError));
    } finally {
      setBusy(false);
    }
  }

  async function join(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy || code.trim().length === 0) return;
    setBusy(true);
    try {
      await onJoinRoom(code.trim());
      setCode("");
      setFormOpen(false);
    } catch (joinError) {
      onError(errorText(joinError));
    } finally {
      setBusy(false);
    }
  }

  return (
    <aside className="relay-rooms">
      <header className="relay-rooms-head">
        <div>
          <span className="relay-eyebrow">Relay</span>
          <h1 className="relay-rooms-title">Rooms</h1>
        </div>
        <button
          type="button"
          className="btn btn-secondary btn-small"
          onClick={() => setFormOpen((open) => !open)}
        >
          {formOpen ? "Close" : "+"}
        </button>
      </header>

      {formOpen ? (
        <div className="relay-room-form">
          <form onSubmit={create}>
            <label className="field">
              <span className="field-label">Room name</span>
              <input
                className="input"
                value={name}
                onChange={(event) => setName(event.target.value)}
                placeholder="general"
                maxLength={40}
                disabled={busy}
              />
            </label>
            <label className="field">
              <span className="field-label">Topic (optional)</span>
              <input
                className="input"
                value={topic}
                onChange={(event) => setTopic(event.target.value)}
                placeholder="What this room is for"
                disabled={busy}
              />
            </label>
            <label className="relay-check">
              <input
                type="checkbox"
                checked={isPrivate}
                onChange={(event) => setIsPrivate(event.target.checked)}
                disabled={busy}
              />
              <span>Private room</span>
            </label>
            <button
              type="submit"
              className="btn btn-primary btn-small btn-block"
              disabled={busy || name.trim().length === 0}
            >
              Create room
            </button>
          </form>

          <form className="relay-join" onSubmit={join}>
            <label className="field">
              <span className="field-label">Join with a code</span>
              <input
                className="input"
                value={code}
                onChange={(event) => setCode(event.target.value)}
                placeholder="Invite code"
                spellCheck={false}
                disabled={busy}
              />
            </label>
            <button
              type="submit"
              className="btn btn-secondary btn-small btn-block"
              disabled={busy || code.trim().length === 0}
            >
              Join room
            </button>
          </form>
        </div>
      ) : null}

      <div className="relay-room-list">
        {rooms.length === 0 ? (
          <p className="relay-empty">
            No rooms yet. Tap <strong>+</strong> to create one, or join with a code.
          </p>
        ) : (
          rooms.map((room) => (
            <button
              key={room.id}
              type="button"
              className={`relay-room ${room.id === activeRoomId ? "active" : ""}`}
              onClick={() => onSelectRoom(room.id)}
            >
              <span className="relay-room-icon" aria-hidden="true">
                <HashIcon size={17} />
              </span>
              <span className="relay-room-body">
                <span className="relay-room-name">
                  {room.name}
                  {room.isPrivate ? <LockIcon size={11} /> : null}
                </span>
                <span className="relay-room-preview">{roomPreview(room)}</span>
              </span>
              <span className="relay-room-count">{room.memberCount}</span>
            </button>
          ))
        )}
      </div>
    </aside>
  );
}
