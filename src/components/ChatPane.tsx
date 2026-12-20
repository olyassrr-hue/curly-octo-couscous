import { useEffect, useRef, useState } from "react";

import type { MemberSummary, Message, RoomSummary, SessionInfo } from "../types";
import { formatDayLabel, sameDay } from "../utils";
import Avatar from "./Avatar";
import Composer from "./Composer";
import { ChatIcon, HashIcon, LockIcon, LogoutIcon } from "./Icons";
import MessageItem from "./MessageItem";

interface ChatPaneProps {
  room: RoomSummary | null;
  session: SessionInfo;
  messages: Message[];
  members: MemberSummary[];
  onSend: (body: string) => Promise<void>;
  onUpload: (file: File) => Promise<void>;
  onRetry: (message: Message) => void;
  onCopyCode: (code: string) => void;
  onSignOut: () => void;
  onError: (text: string) => void;
}

export default function ChatPane({
  room,
  session,
  messages,
  members,
  onSend,
  onUpload,
  onRetry,
  onCopyCode,
  onSignOut,
  onError,
}: ChatPaneProps) {
  const [copied, setCopied] = useState(false);
  const scrollRef = useRef<HTMLDivElement>(null);
  const bottomRef = useRef<HTMLDivElement>(null);

  // Keep the newest message in view when it changes.
  const lastKey = messages.length > 0 ? messages[messages.length - 1].id : "";
  useEffect(() => {
    bottomRef.current?.scrollIntoView({ block: "end" });
  }, [room?.id, lastKey]);

  useEffect(() => {
    if (!copied) return undefined;
    const timer = window.setTimeout(() => setCopied(false), 1500);
    return () => window.clearTimeout(timer);
  }, [copied]);

  if (!room) {
    return (
      <main className="relay-chat">
        <div className="relay-chat-empty">
          <ChatIcon size={38} />
          <h2>Pick a room</h2>
          <p>Choose a room on the left, or make one with the + button.</p>
        </div>
      </main>
    );
  }

  return (
    <main className="relay-chat">
      <header className="relay-chat-head">
        <div className="relay-chat-title">
          <span className="relay-chat-icon" aria-hidden="true">
            <HashIcon size={18} />
          </span>
          <div>
            <h2>
              {room.name}
              {room.isPrivate ? <LockIcon size={12} /> : null}
            </h2>
            <p>
              {members.length || room.memberCount}{" "}
              {(members.length || room.memberCount) === 1 ? "member" : "members"}
              {room.topic ? ` · ${room.topic}` : ""}
            </p>
          </div>
        </div>

        <div className="relay-chat-actions">
          <button
            type="button"
            className="btn btn-ghost btn-small"
            onClick={() => {
              onCopyCode(room.inviteCode);
              setCopied(true);
            }}
            title="Copy the invite code and send it to a friend"
          >
            {copied ? "Code copied" : `Invite code: ${room.inviteCode}`}
          </button>
          <span className="relay-user" title={session.userId}>
            <Avatar name={session.displayName} seed={session.userId} size="sm" />
            <span>{session.displayName}</span>
          </span>
          <button
            type="button"
            className="icon-btn"
            onClick={onSignOut}
            title="Sign out"
            aria-label="Sign out"
          >
            <LogoutIcon size={18} />
          </button>
        </div>
      </header>

      <div className="relay-messages" ref={scrollRef} role="log" aria-label={`Messages in ${room.name}`}>
        {messages.length === 0 ? (
          <div className="relay-chat-empty">
            <HashIcon size={28} />
            <h2>This is the start of #{room.name}.</h2>
            <p>Say hello, send a picture, or send a voice note.</p>
          </div>
        ) : (
          <div className="relay-message-list">
            {messages.map((message, index) => {
              const previous = index > 0 ? messages[index - 1] : null;
              const newDay = !previous || !sameDay(previous.createdAt, message.createdAt);
              return (
                <div key={`${message.id}-${index}`}>
                  {newDay ? (
                    <div className="relay-day" role="separator">
                      <span>{formatDayLabel(message.createdAt)}</span>
                    </div>
                  ) : null}
                  <MessageItem
                    message={message}
                    own={message.authorId === session.userId}
                    onRetry={() => onRetry(message)}
                  />
                </div>
              );
            })}
          </div>
        )}
        <div ref={bottomRef} />
      </div>

      <Composer
        key={room.id}
        roomName={room.name}
        onSend={onSend}
        onUpload={onUpload}
        onError={onError}
      />
    </main>
  );
}
