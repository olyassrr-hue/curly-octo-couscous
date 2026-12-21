import { Fragment, useEffect, useRef, useState } from "react";

import type {
  MemberSummary,
  Message as ChatMessage,
  RoomSummary,
  SessionInfo,
  SyncPhase,
} from "../types";
import {
  formatDayLabel,
  sameDay,
  sessionLabel,
  typingLabel,
} from "../utils";
import Avatar from "./Avatar";
import Composer from "./Composer";
import {
  ArrowDownIcon,
  AtIcon,
  ChatIcon,
  HashIcon,
  LockIcon,
  LogoutIcon,
  MenuIcon,
  UsersIcon,
} from "./Icons";
import MessageBoundary from "./MessageBoundary";
import MessageItem from "./MessageItem";

interface ChatPaneProps {
  room: RoomSummary | null;
  session: SessionInfo;
  sync: { phase: SyncPhase; detail: string | null };
  messages: ChatMessage[];
  typingUsers: MemberSummary[];
  loadingRoom: boolean;
  loadOlderBusy: boolean;
  reachedStart: boolean;
  replyTo: ChatMessage | null;
  editing: ChatMessage | null;
  channelListOpen: boolean;
  membersOpen: boolean;
  onToggleChannels: () => void;
  onToggleMembers: () => void;
  onOpenRooms: () => void;
  onLoadOlder: () => void;
  onReply: (message: ChatMessage) => void;
  onEdit: (message: ChatMessage) => void;
  onCancelReply: () => void;
  onCancelEdit: () => void;
  onSend: (body: string) => Promise<void>;
  onUpload: (file: File) => Promise<void>;
  onTyping: () => void;
  onStopTyping: () => void;
  onLogout: () => Promise<void>;
  onError: (text: string) => void;
}

const GROUP_WINDOW_MS = 5 * 60 * 1000;

export default function ChatPane({
  room,
  session,
  sync,
  messages,
  typingUsers,
  loadingRoom,
  loadOlderBusy,
  reachedStart,
  replyTo,
  editing,
  channelListOpen,
  membersOpen,
  onToggleChannels,
  onToggleMembers,
  onOpenRooms,
  onLoadOlder,
  onReply,
  onEdit,
  onCancelReply,
  onCancelEdit,
  onSend,
  onUpload,
  onTyping,
  onStopTyping,
  onLogout,
  onError,
}: ChatPaneProps) {
  const [menuOpen, setMenuOpen] = useState(false);
  const [atBottom, setAtBottom] = useState(true);
  const menuRef = useRef<HTMLDivElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const bottomRef = useRef<HTMLDivElement>(null);
  const previousRoomIdRef = useRef<string | null>(null);
  const previousCountRef = useRef(0);

  const roomId = room?.id ?? null;
  const roomName = room?.name ?? "Relay";
  const typingNames = typingUsers.map((user) => user.displayName);
  const typingText = typingLabel(typingNames);

  // Close the account menu when clicking outside it.
  useEffect(() => {
    if (!menuOpen) return;
    function handlePointerDown(event: PointerEvent) {
      if (menuRef.current && !menuRef.current.contains(event.target as Node)) {
        setMenuOpen(false);
      }
    }
    document.addEventListener("pointerdown", handlePointerDown);
    return () => document.removeEventListener("pointerdown", handlePointerDown);
  }, [menuOpen]);

  // Close the menu when switching rooms.
  useEffect(() => {
    setMenuOpen(false);
  }, [roomId]);

  // Keep the newest message in view on room change and on new messages when
  // the reader is already near the bottom. Loading older history at the top
  // leaves the scroll position alone.
  useEffect(() => {
    const element = scrollRef.current;
    const previousRoomId = previousRoomIdRef.current;
    const previousCount = previousCountRef.current;
    previousRoomIdRef.current = roomId;
    previousCountRef.current = messages.length;

    if (!roomId) return;
    const roomChanged = previousRoomId !== roomId;
    const nearBottom =
      !element || element.scrollHeight - element.scrollTop - element.clientHeight < 180;
    const grew = messages.length > previousCount;

    if (roomChanged || (grew && nearBottom)) {
      const frame = requestAnimationFrame(() => {
        bottomRef.current?.scrollIntoView({ block: "end" });
        if (roomChanged) setAtBottom(true);
      });
      return () => cancelAnimationFrame(frame);
    }
    return undefined;
  }, [roomId, messages]);

  function handleScroll() {
    const element = scrollRef.current;
    if (!element) return;
    setAtBottom(element.scrollHeight - element.scrollTop - element.clientHeight < 140);
  }

  function jumpToPresent() {
    bottomRef.current?.scrollIntoView({ behavior: "smooth", block: "end" });
    setAtBottom(true);
  }

  async function handleLogoutClick() {
    setMenuOpen(false);
    await onLogout();
  }

  const syncLabel =
    sync.phase === "syncing"
      ? "Connected"
      : sync.phase === "connecting"
        ? "Connecting…"
        : "Reconnecting…";

  return (
    <main className="chat-pane">
      <header className="chat-header">
        <button
          type="button"
          className="icon-btn desktop-only"
          onClick={onToggleChannels}
          title={channelListOpen ? "Hide room list" : "Show room list"}
          aria-label={channelListOpen ? "Hide room list" : "Show room list"}
        >
          <MenuIcon size={20} />
        </button>

        <div className="chat-heading">
          <div className="chat-name-row">
            <span className="chat-name-icon" aria-hidden="true">
              {room ? (
                room.isDirect ? (
                  <AtIcon size={20} />
                ) : (
                  <HashIcon size={20} />
                )
              ) : (
                <ChatIcon size={20} />
              )}
            </span>
            <h2 className="chat-name" title={roomName}>
              {roomName}
            </h2>
            {room?.isEncrypted ? (
              <span className="badge-soft" title="End-to-end encrypted room">
                <LockIcon size={12} /> Encrypted
              </span>
            ) : null}
          </div>
          {room?.topic ? (
            <p className="chat-topic" title={room.topic}>
              {room.topic}
            </p>
          ) : (
            <p className="chat-topic chat-topic-muted">
              {room
                ? `${room.members} ${room.members === 1 ? "member" : "members"}`
                : "Relay chat"}
            </p>
          )}
        </div>

        <div className="chat-actions">
          <span
            className={`sync-badge sync-${sync.phase}`}
            title={sync.detail ?? syncLabel}
            role="status"
          >
            <span className="sync-badge-dot" aria-hidden="true" />
            <span className="sync-badge-label">{syncLabel}</span>
          </span>

          {room ? (
            <button
              type="button"
              className="icon-btn desktop-only"
              onClick={onToggleMembers}
              title={membersOpen ? "Hide members" : "Show members"}
              aria-label={membersOpen ? "Hide members" : "Show members"}
            >
              <UsersIcon size={20} />
            </button>
          ) : null}

          <div className="user-menu-wrap" ref={menuRef}>
            <button
              type="button"
              className="user-chip"
              onClick={() => setMenuOpen((open) => !open)}
              aria-haspopup="menu"
              aria-expanded={menuOpen}
              title="Account menu"
            >
              <Avatar name={sessionLabel(session)} seed={session.userId} size="sm" />
              <span className="user-chip-name">{sessionLabel(session)}</span>
            </button>
            {menuOpen ? (
              <div className="menu-popover" role="menu">
                <div className="menu-account">
                  <Avatar name={sessionLabel(session)} seed={session.userId} size="md" />
                  <div className="menu-account-text">
                    <span className="menu-account-name">{sessionLabel(session)}</span>
                    <span className="menu-account-id">{session.userId}</span>
                    <span className="menu-account-server">{session.server}</span>
                  </div>
                </div>
                <div className="menu-divider" />
                <button
                  type="button"
                  className="menu-item danger"
                  role="menuitem"
                  onClick={() => void handleLogoutClick()}
                >
                  <LogoutIcon size={17} />
                  Log out
                </button>
              </div>
            ) : null}
          </div>
        </div>
      </header>

      {sync.phase === "error" ? (
        <div className="sync-banner" role="status">
          <span className="sync-banner-dot" aria-hidden="true" />
          <span>
            Connection problem. Relay keeps retrying.
            {sync.detail ? ` ${sync.detail.slice(0, 140)}` : ""}
          </span>
        </div>
      ) : null}

      {!room ? (
        <div className="chat-empty">
          <div className="chat-empty-art" aria-hidden="true">
            <ChatIcon size={38} />
          </div>
          <h3>Choose a room to start talking</h3>
          <p>
            Pick a room from the list, or open a space on the left to see its rooms.
          </p>
          <button type="button" className="btn btn-primary mobile-only" onClick={onOpenRooms}>
            Open rooms
          </button>
        </div>
      ) : (
        <>
          <div
            className="message-scroll"
            ref={scrollRef}
            onScroll={handleScroll}
            role="log"
            aria-label={`Messages in ${room.name}`}
          >
            {messages.length > 0 && !reachedStart ? (
              <div className="load-older">
                <button
                  type="button"
                  className="btn btn-ghost btn-small"
                  onClick={onLoadOlder}
                  disabled={loadOlderBusy}
                >
                  {loadOlderBusy ? (
                    <>
                      <span className="spinner spinner-small" /> Loading…
                    </>
                  ) : (
                    "Load older messages"
                  )}
                </button>
              </div>
            ) : null}

            {loadingRoom && messages.length === 0 ? (
              <div className="stream-loading" role="status">
                <span className="spinner" />
                <span>Loading messages…</span>
              </div>
            ) : messages.length === 0 ? (
              <div className="stream-empty">
                <div className="stream-empty-icon" aria-hidden="true">
                  <HashIcon size={26} />
                </div>
                <h3>
                  {room.isDirect ? `This is the start of your chat with ${room.name}` : `Welcome to #${room.name}`}
                </h3>
                <p>No messages here yet. Say hello or share a file.</p>
              </div>
            ) : (
              <div className="message-list">
                {messages.map((message, index) => {
                  const previous = index > 0 ? messages[index - 1] : null;
                  const newDay = !previous || !sameDay(previous.timestampMs, message.timestampMs);
                  const grouped =
                    Boolean(previous) &&
                    !newDay &&
                    previous?.senderId === message.senderId &&
                    message.timestampMs - (previous?.timestampMs ?? 0) < GROUP_WINDOW_MS &&
                    !message.replyTo &&
                    message.sendState === "sent" &&
                    !message.isRedacted &&
                    !message.isUndecryptable;

                  return (
                    <Fragment key={`${message.id}-${index}`}>
                      {newDay ? (
                        <div className="date-divider" role="separator">
                          <span>{formatDayLabel(message.timestampMs)}</span>
                        </div>
                      ) : null}
                      <MessageBoundary>
                        <MessageItem
                          message={message}
                          grouped={grouped}
                          roomId={room.id}
                          onReply={onReply}
                          onEdit={onEdit}
                          onError={onError}
                        />
                      </MessageBoundary>
                    </Fragment>
                  );
                })}
              </div>
            )}

            {typingText ? (
              <div className="typing-row" role="status">
                <span className="typing-dots" aria-hidden="true">
                  <i />
                  <i />
                  <i />
                </span>
                <span>{typingText}…</span>
              </div>
            ) : null}

            <div ref={bottomRef} className="scroll-anchor" />
          </div>

          {!atBottom && messages.length > 0 ? (
            <button type="button" className="jump-present" onClick={jumpToPresent}>
              <ArrowDownIcon size={15} />
              Jump to present
            </button>
          ) : null}

          <Composer
            key={room.id}
            roomName={room.isDirect ? room.name : `#${room.name}`}
            disabled={false}
            replyTo={replyTo}
            editing={editing}
            onCancelReply={onCancelReply}
            onCancelEdit={onCancelEdit}
            onSend={onSend}
            onUpload={onUpload}
            onTyping={onTyping}
            onStopTyping={onStopTyping}
            onError={onError}
          />
        </>
      )}
    </main>
  );
}
