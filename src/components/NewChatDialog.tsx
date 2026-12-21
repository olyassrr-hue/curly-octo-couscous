import { useEffect, useState, type FormEvent } from "react";

import { api, errorText } from "../api";
import type { RoomSummary } from "../types";
import { CloseIcon, HashIcon, PlanetIcon } from "./Icons";

type Tab = "room" | "space" | "dm" | "browse";

interface NewChatDialogProps {
  spaces: RoomSummary[];
  currentSpaceId: string | null;
  onClose: () => void;
  /** A room (or space) was created, joined or opened. */
  onDone: (roomId: string | null, spaceId: string | null) => void;
}

const TABS: { id: Tab; label: string }[] = [
  { id: "room", label: "New room" },
  { id: "space", label: "New space" },
  { id: "dm", label: "Message" },
  { id: "browse", label: "Browse" },
];

export default function NewChatDialog({
  spaces,
  currentSpaceId,
  onClose,
  onDone,
}: NewChatDialogProps) {
  const [tab, setTab] = useState<Tab>("room");
  const [name, setName] = useState("");
  const [topic, setTopic] = useState("");
  const [spaceId, setSpaceId] = useState<string>(currentSpaceId ?? "");
  const [isPublic, setIsPublic] = useState(false);
  const [person, setPerson] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [found, setFound] = useState<RoomSummary[] | null>(null);

  useEffect(() => {
    function handleKey(event: KeyboardEvent) {
      if (event.key === "Escape") onClose();
    }
    document.addEventListener("keydown", handleKey);
    return () => document.removeEventListener("keydown", handleKey);
  }, [onClose]);

  useEffect(() => {
    if (tab !== "browse") return;
    let cancelled = false;
    setFound(null);
    setError(null);
    api
      .discover()
      .then((rooms) => {
        if (!cancelled) setFound(rooms);
      })
      .catch((loadError: unknown) => {
        if (!cancelled) setError(errorText(loadError));
      });
    return () => {
      cancelled = true;
    };
  }, [tab]);

  async function run(action: () => Promise<void>) {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      await action();
    } catch (actionError) {
      setError(errorText(actionError));
    } finally {
      setBusy(false);
    }
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    void run(async () => {
      if (tab === "room") {
        const id = await api.createRoom(
          name.trim(),
          topic.trim() || null,
          spaceId || null,
          isPublic,
        );
        onDone(id, spaceId || null);
      } else if (tab === "space") {
        const id = await api.createSpace(name.trim(), isPublic);
        onDone(null, id);
      } else if (tab === "dm") {
        const id = await api.startDirect(person.trim());
        onDone(id, null);
      }
    });
  }

  function join(room: RoomSummary) {
    void run(async () => {
      await api.joinRoom(room.id);
      onDone(room.isSpace ? null : room.id, room.isSpace ? room.id : (room.parentSpaceIds[0] ?? null));
    });
  }

  const submitLabel =
    tab === "room" ? "Create room" : tab === "space" ? "Create space" : "Open conversation";

  return (
    <div className="dialog-backdrop" role="presentation" onClick={onClose}>
      <div
        className="dialog"
        role="dialog"
        aria-modal="true"
        aria-label="New room, space or message"
        onClick={(event) => event.stopPropagation()}
      >
        <div className="dialog-head">
          <h2>Start something</h2>
          <button type="button" className="icon-btn" onClick={onClose} aria-label="Close">
            <CloseIcon size={18} />
          </button>
        </div>

        <div className="dialog-tabs" role="tablist">
          {TABS.map((item) => (
            <button
              key={item.id}
              type="button"
              role="tab"
              aria-selected={tab === item.id}
              className={`dialog-tab ${tab === item.id ? "active" : ""}`}
              onClick={() => {
                setTab(item.id);
                setError(null);
              }}
            >
              {item.label}
            </button>
          ))}
        </div>

        {tab === "browse" ? (
          <div className="dialog-body">
            {found === null && !error ? (
              <div className="dialog-note">
                <span className="spinner spinner-small" /> Looking for public rooms…
              </div>
            ) : null}
            {found?.length === 0 ? (
              <p className="dialog-note">There is nothing new to join right now.</p>
            ) : null}
            <ul className="dialog-list">
              {found?.map((room) => (
                <li key={room.id} className="dialog-list-item">
                  <span className="dialog-list-icon">
                    {room.isSpace ? <PlanetIcon size={18} /> : <HashIcon size={18} />}
                  </span>
                  <span className="dialog-list-text">
                    <strong>{room.name}</strong>
                    <small>
                      {room.isSpace ? "Space" : "Room"} · {room.members}{" "}
                      {room.members === 1 ? "member" : "members"}
                      {room.topic ? ` · ${room.topic}` : ""}
                    </small>
                  </span>
                  <button
                    type="button"
                    className="btn btn-secondary btn-small"
                    onClick={() => join(room)}
                    disabled={busy}
                  >
                    Join
                  </button>
                </li>
              ))}
            </ul>
            {error ? (
              <div className="form-error" role="alert">
                {error}
              </div>
            ) : null}
          </div>
        ) : (
          <form className="dialog-body" onSubmit={submit}>
            {tab === "dm" ? (
              <label className="field">
                <span className="field-label">Username</span>
                <input
                  className="input"
                  value={person}
                  onChange={(event) => setPerson(event.target.value)}
                  placeholder="alice"
                  autoCapitalize="none"
                  autoCorrect="off"
                  spellCheck={false}
                  required
                  autoFocus
                  disabled={busy}
                />
              </label>
            ) : (
              <>
                <label className="field">
                  <span className="field-label">{tab === "room" ? "Room name" : "Space name"}</span>
                  <input
                    className="input"
                    value={name}
                    onChange={(event) => setName(event.target.value)}
                    placeholder={tab === "room" ? "game-night" : "Friends"}
                    maxLength={48}
                    required
                    autoFocus
                    disabled={busy}
                  />
                </label>

                {tab === "room" ? (
                  <>
                    <label className="field">
                      <span className="field-label">Topic (optional)</span>
                      <input
                        className="input"
                        value={topic}
                        onChange={(event) => setTopic(event.target.value)}
                        maxLength={200}
                        disabled={busy}
                      />
                    </label>
                    <label className="field">
                      <span className="field-label">Inside space</span>
                      <select
                        className="input"
                        value={spaceId}
                        onChange={(event) => setSpaceId(event.target.value)}
                        disabled={busy}
                      >
                        <option value="">No space</option>
                        {spaces.map((space) => (
                          <option key={space.id} value={space.id}>
                            {space.name}
                          </option>
                        ))}
                      </select>
                    </label>
                  </>
                ) : null}

                <label className="check-row">
                  <input
                    type="checkbox"
                    checked={isPublic}
                    onChange={(event) => setIsPublic(event.target.checked)}
                    disabled={busy}
                  />
                  <span>
                    Public — anyone on this server can find and join it
                  </span>
                </label>
              </>
            )}

            {error ? (
              <div className="form-error" role="alert">
                {error}
              </div>
            ) : null}

            <button className="btn btn-primary btn-block" type="submit" disabled={busy}>
              {busy ? <span className="spinner spinner-small" /> : submitLabel}
            </button>
          </form>
        )}
      </div>
    </div>
  );
}
