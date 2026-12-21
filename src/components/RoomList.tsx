import { useMemo, useState } from "react";

import type { RoomSummary, SessionInfo } from "../types";
import { sessionLabel } from "../utils";
import Avatar from "./Avatar";
import {
  AtIcon,
  CloseIcon,
  HashIcon,
  LockIcon,
  PlusIcon,
  SearchIcon,
} from "./Icons";

interface RoomListProps {
  rooms: RoomSummary[];
  space: RoomSummary | null;
  activeRoomId: string | null;
  onSelectRoom: (roomId: string) => void;
  drawerOpen: boolean;
  onCloseDrawer: () => void;
  session: SessionInfo;
  onNew: () => void;
}

interface Section {
  title: string;
  rooms: RoomSummary[];
}

export default function RoomList({
  rooms,
  space,
  activeRoomId,
  onSelectRoom,
  drawerOpen,
  onCloseDrawer,
  session,
  onNew,
}: RoomListProps) {
  const [query, setQuery] = useState("");

  const sections = useMemo<Section[]>(() => {
    const needle = query.trim().toLowerCase();
    const visible = needle
      ? rooms.filter(
          (room) =>
            room.name.toLowerCase().includes(needle) ||
            (room.topic ?? "").toLowerCase().includes(needle),
        )
      : rooms;

    if (space) {
      return [{ title: "Rooms", rooms: visible }];
    }
    const direct = visible.filter((room) => room.isDirect);
    const group = visible.filter((room) => !room.isDirect);
    return [
      { title: "Direct messages", rooms: direct },
      { title: "Rooms", rooms: group },
    ].filter((section) => section.rooms.length > 0);
  }, [rooms, space, query]);

  const total = rooms.length;

  return (
    <aside className={`room-list ${drawerOpen ? "drawer-open" : ""}`} aria-label="Rooms">
      <div className="room-list-head">
        <div className="room-list-title-wrap">
          <span className="room-list-eyebrow">{space ? "Space" : "Home"}</span>
          <h2 className="room-list-title">{space ? space.name : "All rooms"}</h2>
        </div>
        <button
          className="icon-btn"
          type="button"
          onClick={onNew}
          aria-label="New room, space or message"
          title="New room, space or message"
        >
          <PlusIcon size={18} />
        </button>
        <button
          className="icon-btn drawer-close"
          type="button"
          onClick={onCloseDrawer}
          aria-label="Close rooms"
        >
          <CloseIcon size={18} />
        </button>
      </div>

      <div className="room-search">
        <SearchIcon size={15} />
        <input
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          placeholder="Find a room"
          aria-label="Find a room"
          autoCapitalize="none"
          autoCorrect="off"
          spellCheck={false}
        />
        {query ? (
          <button
            type="button"
            className="search-clear"
            onClick={() => setQuery("")}
            aria-label="Clear search"
          >
            <CloseIcon size={13} />
          </button>
        ) : null}
      </div>

      <div className="room-list-scroll">
        {space?.topic ? <p className="space-topic">{space.topic}</p> : null}

        {total === 0 ? (
          <div className="room-list-empty">
            <div className="room-list-empty-icon">
              <HashIcon size={22} />
            </div>
            <p className="room-list-empty-title">
              {space ? "This space has no joined rooms yet." : "No rooms yet."}
            </p>
            <p className="room-list-empty-text">
              {space
                ? "Tap + to create a room here or browse public rooms to join."
                : "Tap + to create a room, start a direct message or browse public rooms."}
            </p>
          </div>
        ) : sections.length === 0 ? (
          <div className="room-list-empty">
            <p className="room-list-empty-title">No rooms match “{query}”.</p>
          </div>
        ) : (
          sections.map((section) => (
            <section className="room-section" key={section.title}>
              <h3 className="room-section-title">
                {section.title}
                <span className="room-section-count">{section.rooms.length}</span>
              </h3>
              <ul className="room-items">
                {section.rooms.map((room) => {
                  const active = room.id === activeRoomId;
                  return (
                    <li key={room.id}>
                      <button
                        type="button"
                        className={`room-item ${active ? "active" : ""} ${
                          room.unread > 0 && !active ? "unread" : ""
                        }`}
                        onClick={() => onSelectRoom(room.id)}
                        aria-current={active ? "page" : undefined}
                        title={room.topic ?? room.name}
                      >
                        <span className="room-item-icon" aria-hidden="true">
                          {room.isDirect ? <AtIcon size={17} /> : <HashIcon size={17} />}
                        </span>
                        <span className="room-item-body">
                          <span className="room-item-name-row">
                            <span className="room-item-name">{room.name}</span>
                            {room.isEncrypted ? (
                              <span className="room-lock" title="Encrypted room">
                                <LockIcon size={12} />
                              </span>
                            ) : null}
                          </span>
                          {room.lastMessage ? (
                            <span className="room-item-preview">{room.lastMessage}</span>
                          ) : null}
                        </span>
                        {room.mentions > 0 ? (
                          <span className="badge badge-mention" aria-label={`${room.mentions} mentions`}>
                            {room.mentions > 99 ? "99+" : room.mentions}
                          </span>
                        ) : room.unread > 0 && !active ? (
                          <span className="badge badge-unread" aria-label={`${room.unread} unread`}>
                            {room.unread > 99 ? "99+" : room.unread}
                          </span>
                        ) : null}
                      </button>
                    </li>
                  );
                })}
              </ul>
            </section>
          ))
        )}
      </div>

      <div className="room-list-footer">
        <Avatar name={sessionLabel(session)} seed={session.userId} size="sm" />
        <div className="room-list-user">
          <span className="room-list-user-name">{sessionLabel(session)}</span>
          <span className="room-list-user-id">{session.userId}</span>
        </div>
        <span className="sync-dot" aria-hidden="true" />
      </div>
    </aside>
  );
}
