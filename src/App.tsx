import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

import { api, clearMediaCache, errorText, fileToBase64 } from "./api";
import ChatPane from "./components/ChatPane";
import { ChatIcon, CloseIcon } from "./components/Icons";
import LoginScreen from "./components/LoginScreen";
import NewChatDialog from "./components/NewChatDialog";
import MemberSidebar from "./components/MemberSidebar";
import MobileTabBar from "./components/MobileTabBar";
import RoomList from "./components/RoomList";
import SpaceRail from "./components/SpaceRail";
import type {
  CoreEvent,
  MemberSummary,
  Message,
  MobileDrawer,
  MobileTab,
  RoomSummary,
  SessionInfo,
  SyncPhase,
} from "./types";
import { roomsForSpace, sessionLabel, splitRooms } from "./utils";

const EMPTY_MESSAGES: Message[] = [];
const EMPTY_MEMBERS: MemberSummary[] = [];

interface Notice {
  id: number;
  text: string;
  tone: "info" | "error";
}

export default function App() {
  const [booted, setBooted] = useState(false);
  const [session, setSession] = useState<SessionInfo | null>(null);
  const [rooms, setRooms] = useState<RoomSummary[]>([]);
  const [selectedSpaceId, setSelectedSpaceId] = useState<string | null>(null);
  const [activeRoomId, setActiveRoomId] = useState<string | null>(null);
  const [messagesByRoom, setMessagesByRoom] = useState<Record<string, Message[]>>({});
  const [membersByRoom, setMembersByRoom] = useState<Record<string, MemberSummary[]>>({});
  const [typingByRoom, setTypingByRoom] = useState<Record<string, MemberSummary[]>>({});
  const [sync, setSync] = useState<{ phase: SyncPhase; detail: string | null }>({
    phase: "connecting",
    detail: null,
  });
  const [loadingRoomId, setLoadingRoomId] = useState<string | null>(null);
  const [reachedStart, setReachedStart] = useState<Record<string, boolean>>({});
  const [loadOlderBusy, setLoadOlderBusy] = useState(false);
  const [replyTo, setReplyTo] = useState<Message | null>(null);
  const [editing, setEditing] = useState<Message | null>(null);
  const [channelListOpen, setChannelListOpen] = useState(true);
  const [membersOpen, setMembersOpen] = useState(true);
  const [drawer, setDrawer] = useState<MobileDrawer>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [newOpen, setNewOpen] = useState(false);

  const noticeId = useRef(0);
  const typingTimer = useRef<number | null>(null);
  const typingSentFor = useRef<string | null>(null);

  const showNotice = useCallback((text: string, tone: Notice["tone"] = "error") => {
    noticeId.current += 1;
    setNotice({ id: noticeId.current, text, tone });
  }, []);

  const resetSessionState = useCallback(() => {
    clearMediaCache();
    setRooms([]);
    setSelectedSpaceId(null);
    setActiveRoomId(null);
    setMessagesByRoom({});
    setMembersByRoom({});
    setTypingByRoom({});
    setSync({ phase: "connecting", detail: null });
    setLoadingRoomId(null);
    setReachedStart({});
    setLoadOlderBusy(false);
    setReplyTo(null);
    setEditing(null);
    setChannelListOpen(true);
    setMembersOpen(true);
    setDrawer(null);
  }, []);

  // Register the event listener first, then restore the session, so no early
  // rooms/session events can be missed during bootstrap.
  useEffect(() => {
    let disposed = false;
    let unlisten: UnlistenFn | undefined;

    function handleCoreEvent(event: CoreEvent) {
      switch (event.type) {
        case "sessionChanged":
          setSession(event.session);
          if (!event.session) resetSessionState();
          break;
        case "syncState":
          setSync({ phase: event.state, detail: event.detail });
          break;
        case "roomsUpdated":
          setRooms(event.rooms);
          break;
        case "timelineUpdated":
          setMessagesByRoom((previous) => ({
            ...previous,
            [event.roomId]: event.messages,
          }));
          break;
        case "typing":
          setTypingByRoom((previous) => ({
            ...previous,
            [event.roomId]: event.users,
          }));
          break;
        case "error":
          showNotice(event.message, "error");
          break;
      }
    }

    void (async () => {
      try {
        unlisten = await listen<CoreEvent>("core://event", (event) => {
          if (!disposed) handleCoreEvent(event.payload);
        });
        if (disposed) {
          unlisten();
          return;
        }
        const result = await api.bootstrap();
        if (disposed) return;
        setSession(result.session);
        setBooted(true);
      } catch (bootstrapError) {
        if (disposed) return;
        showNotice(errorText(bootstrapError), "error");
        setBooted(true);
      }
    })();

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [resetSessionState, showNotice]);

  // Auto-dismiss notices.
  useEffect(() => {
    if (!notice) return;
    const timer = window.setTimeout(() => setNotice(null), 5000);
    return () => window.clearTimeout(timer);
  }, [notice]);

  const { spaces, joined } = useMemo(() => splitRooms(rooms), [rooms]);
  const visibleRooms = useMemo(
    () => roomsForSpace(joined, selectedSpaceId),
    [joined, selectedSpaceId],
  );
  const selectedSpace = useMemo(
    () => spaces.find((space) => space.id === selectedSpaceId) ?? null,
    [spaces, selectedSpaceId],
  );
  const activeRoom = useMemo(
    () => joined.find((room) => room.id === activeRoomId) ?? null,
    [joined, activeRoomId],
  );
  const activeMessages = activeRoomId
    ? messagesByRoom[activeRoomId] ?? EMPTY_MESSAGES
    : EMPTY_MESSAGES;
  const activeMembers = activeRoomId
    ? membersByRoom[activeRoomId] ?? EMPTY_MEMBERS
    : EMPTY_MEMBERS;
  const activeTyping = (activeRoomId ? typingByRoom[activeRoomId] ?? EMPTY_MEMBERS : EMPTY_MEMBERS)
    .filter((user) => user.userId !== session?.userId);
  const activeReachedStart = activeRoomId ? Boolean(reachedStart[activeRoomId]) : false;
  const totalUnread = joined.reduce(
    (total, room) => total + (room.id === activeRoomId ? 0 : room.unread),
    0,
  );

  // If the selected space disappears, fall back to Home.
  useEffect(() => {
    if (selectedSpaceId && rooms.length > 0 && !spaces.some((space) => space.id === selectedSpaceId)) {
      setSelectedSpaceId(null);
    }
  }, [rooms.length, spaces, selectedSpaceId]);

  // If the active room disappears (left or removed), clear it.
  useEffect(() => {
    if (session && activeRoomId && rooms.length > 0 && !joined.some((room) => room.id === activeRoomId)) {
      setActiveRoomId(null);
      setReplyTo(null);
      setEditing(null);
    }
  }, [session, activeRoomId, rooms.length, joined]);

  // Pick a sensible first room once the room list arrives.
  useEffect(() => {
    if (!session || activeRoomId) return;
    const candidate = roomsForSpace(joined, selectedSpaceId)[0];
    if (candidate) {
      setActiveRoomId(candidate.id);
      setReplyTo(null);
      setEditing(null);
    }
  }, [session, activeRoomId, joined, selectedSpaceId]);

  // Open the active room (loads timeline and members, starts subscriptions).
  useEffect(() => {
    if (!session || !activeRoomId) return;
    let cancelled = false;
    const roomId = activeRoomId;
    setLoadingRoomId(roomId);
    api
      .openRoom(roomId)
      .then((view) => {
        if (cancelled) return;
        setMessagesByRoom((previous) => ({ ...previous, [view.roomId]: view.messages }));
        setMembersByRoom((previous) => ({ ...previous, [view.roomId]: view.members }));
        setLoadingRoomId(null);
      })
      .catch((openError: unknown) => {
        if (cancelled) return;
        setLoadingRoomId(null);
        showNotice(errorText(openError), "error");
      });
    return () => {
      cancelled = true;
    };
  }, [activeRoomId, session, showNotice]);

  // Mark the room read when it opens and whenever a new message arrives in it.
  const lastMessageKey =
    activeMessages.length > 0
      ? `${activeMessages.length}:${activeMessages[activeMessages.length - 1].id}`
      : "";

  useEffect(() => {
    if (!session || !activeRoomId || !lastMessageKey) return;
    const roomId = activeRoomId;
    const timer = window.setTimeout(() => {
      void api
        .markRoomRead(roomId)
        .then(() => {
          setRooms((previous) =>
            previous.map((room) =>
              room.id === roomId ? { ...room, unread: 0, mentions: 0 } : room,
            ),
          );
        })
        .catch(() => undefined);
    }, 300);
    return () => window.clearTimeout(timer);
  }, [session, activeRoomId, lastMessageKey]);

  const stopTyping = useCallback((roomId?: string) => {
    const target = roomId ?? typingSentFor.current;
    if (typingTimer.current !== null) {
      window.clearTimeout(typingTimer.current);
      typingTimer.current = null;
    }
    if (target && typingSentFor.current === target) {
      typingSentFor.current = null;
      void api.sendTyping(target, false).catch(() => undefined);
    }
  }, []);

  // Stop typing when the room changes or the app unmounts.
  useEffect(() => {
    return () => stopTyping();
  }, [activeRoomId, stopTyping]);

  const notifyTyping = useCallback(() => {
    const roomId = activeRoomId;
    if (!roomId) return;
    if (typingSentFor.current && typingSentFor.current !== roomId) {
      stopTyping(typingSentFor.current);
    }
    if (typingSentFor.current !== roomId) {
      typingSentFor.current = roomId;
      void api.sendTyping(roomId, true).catch(() => undefined);
    }
    if (typingTimer.current !== null) window.clearTimeout(typingTimer.current);
    typingTimer.current = window.setTimeout(() => {
      if (typingSentFor.current === roomId) stopTyping(roomId);
    }, 4000);
  }, [activeRoomId, stopTyping]);

  const handleLogin = useCallback(
    async (server: string, username: string, password: string) => {
      const info = await api.login(server, username, password);
      setSession(info);
      setSelectedSpaceId(null);
      setActiveRoomId(null);
      setSync({ phase: "connecting", detail: null });
    },
    [],
  );

  const handleSignUp = useCallback(
    async (
      server: string,
      username: string,
      password: string,
      displayName: string,
      inviteCode: string,
    ) => {
      const info = await api.signUp(
        server,
        username,
        password,
        displayName || null,
        inviteCode || null,
      );
      setSession(info);
      setSelectedSpaceId(null);
      setActiveRoomId(null);
      setSync({ phase: "connecting", detail: null });
    },
    [],
  );

  const handleLogout = useCallback(async () => {
    try {
      await api.logout();
    } catch (logoutError) {
      showNotice(errorText(logoutError), "error");
    }
    stopTyping();
    resetSessionState();
    setSession(null);
  }, [resetSessionState, showNotice, stopTyping]);

  const handleSelectRoom = useCallback((roomId: string) => {
    setActiveRoomId(roomId);
    setReplyTo(null);
    setEditing(null);
    setDrawer(null);
  }, []);

  const handleSelectSpace = useCallback(
    (spaceId: string | null) => {
      setSelectedSpaceId(spaceId);
      setDrawer((current) => (current === "spaces" ? "rooms" : current));
      const candidates = roomsForSpace(joined, spaceId);
      setActiveRoomId((current) => {
        if (current && candidates.some((room) => room.id === current)) return current;
        return candidates[0]?.id ?? null;
      });
      setReplyTo(null);
      setEditing(null);
    },
    [joined],
  );

  const handleLoadOlder = useCallback(async () => {
    const roomId = activeRoomId;
    if (!roomId || loadOlderBusy) return;
    setLoadOlderBusy(true);
    try {
      const reached = await api.loadOlder(roomId);
      if (reached) {
        setReachedStart((previous) => ({ ...previous, [roomId]: true }));
      }
    } catch (loadError) {
      showNotice(errorText(loadError), "error");
    } finally {
      setLoadOlderBusy(false);
    }
  }, [activeRoomId, loadOlderBusy, showNotice]);

  const handleSend = useCallback(
    async (body: string) => {
      const roomId = activeRoomId;
      if (!roomId) throw new Error("Open a room first.");
      stopTyping(roomId);

      if (editing) {
        if (!editing.eventId) throw new Error("This message is still sending. Try again in a moment.");
        await api.editMessage(roomId, editing.eventId, body);
        setEditing(null);
        setReplyTo(null);
        return;
      }

      await api.sendMessage(roomId, body, replyTo?.eventId ?? null);
      setReplyTo(null);
    },
    [activeRoomId, editing, replyTo, stopTyping],
  );

  const handleUpload = useCallback(
    async (file: File) => {
      const roomId = activeRoomId;
      if (!roomId) throw new Error("Open a room first.");
      const dataBase64 = await fileToBase64(file);
      await api.sendAttachment(
        roomId,
        file.name,
        file.type || "application/octet-stream",
        dataBase64,
      );
      setReplyTo(null);
    },
    [activeRoomId],
  );

  const handleReply = useCallback((message: Message) => {
    setEditing(null);
    setReplyTo(message);
  }, []);

  const handleEdit = useCallback((message: Message) => {
    setReplyTo(null);
    setEditing(message);
  }, []);

  const handleCancelReply = useCallback(() => setReplyTo(null), []);
  const handleCancelEdit = useCallback(() => setEditing(null), []);

  const handleMobileTab = useCallback(
    (tab: MobileTab) => {
      if (tab === "chat") setDrawer(null);
      else if (tab === "spaces") setDrawer("spaces");
      else if (tab === "rooms") setDrawer("rooms");
      else setDrawer(activeRoom ? "members" : "rooms");
    },
    [activeRoom],
  );

  const mobileTab: MobileTab =
    drawer === "spaces"
      ? "spaces"
      : drawer === "rooms"
        ? "rooms"
        : drawer === "members" && activeRoom
          ? "members"
          : "chat";

  if (!booted) {
    return (
      <div className="splash">
        <div className="splash-mark">
          <ChatIcon size={36} />
        </div>
        <div className="splash-name">Relay</div>
        <div className="splash-status" role="status">
          <span className="spinner spinner-small" /> Opening Relay…
        </div>
      </div>
    );
  }

  if (!session) {
    return (
      <>
        <LoginScreen onLogin={handleLogin} onSignUp={handleSignUp} />
        {notice ? (
          <div className={`toast toast-${notice.tone}`} role="alert">
            <span className="toast-text">{notice.text}</span>
            <button
              type="button"
              className="icon-btn icon-btn-small"
              onClick={() => setNotice(null)}
              aria-label="Dismiss message"
            >
              <CloseIcon size={15} />
            </button>
          </div>
        ) : null}
      </>
    );
  }

  const shellClasses = [
    "app-shell",
    channelListOpen ? "" : "channels-collapsed",
    membersOpen ? "" : "members-collapsed",
  ]
    .filter(Boolean)
    .join(" ");

  return (
    <>
      <div className={shellClasses}>
        <SpaceRail
          rooms={rooms}
          spaces={spaces}
          selectedSpaceId={selectedSpaceId}
          onSelectSpace={handleSelectSpace}
          drawerOpen={drawer === "spaces"}
          onCloseDrawer={() => setDrawer(null)}
          sessionName={sessionLabel(session)}
          sessionUserId={session.userId}
          onNew={() => setNewOpen(true)}
        />

        <RoomList
          rooms={visibleRooms}
          space={selectedSpace}
          activeRoomId={activeRoomId}
          onSelectRoom={handleSelectRoom}
          drawerOpen={drawer === "rooms"}
          onCloseDrawer={() => setDrawer(null)}
          session={session}
          onNew={() => setNewOpen(true)}
        />

        <ChatPane
          room={activeRoom}
          session={session}
          sync={sync}
          messages={activeMessages}
          typingUsers={activeTyping}
          loadingRoom={loadingRoomId === activeRoomId}
          loadOlderBusy={loadOlderBusy}
          reachedStart={activeReachedStart}
          replyTo={replyTo}
          editing={editing}
          channelListOpen={channelListOpen}
          membersOpen={membersOpen}
          onToggleChannels={() => setChannelListOpen((open) => !open)}
          onToggleMembers={() => setMembersOpen((open) => !open)}
          onOpenRooms={() => setDrawer("rooms")}
          onLoadOlder={() => void handleLoadOlder()}
          onReply={handleReply}
          onEdit={handleEdit}
          onCancelReply={handleCancelReply}
          onCancelEdit={handleCancelEdit}
          onSend={handleSend}
          onUpload={handleUpload}
          onTyping={notifyTyping}
          onStopTyping={() => stopTyping()}
          onLogout={handleLogout}
          onError={(text) => showNotice(text, "error")}
        />

        <MemberSidebar
          roomName={activeRoom?.name ?? null}
          members={activeMembers}
          typingUsers={activeTyping}
          encrypted={activeRoom?.isEncrypted ?? false}
          drawerOpen={drawer === "members" && Boolean(activeRoom)}
          onCloseDrawer={() => setDrawer(null)}
        />

        {drawer ? (
          <button
            type="button"
            className="drawer-backdrop"
            aria-label="Close panel"
            onClick={() => setDrawer(null)}
          />
        ) : null}

        <MobileTabBar active={mobileTab} unread={totalUnread} onSelect={handleMobileTab} />
      </div>

      {newOpen ? (
        <NewChatDialog
          spaces={spaces}
          currentSpaceId={selectedSpaceId}
          onClose={() => setNewOpen(false)}
          onDone={(roomId, spaceId) => {
            setNewOpen(false);
            if (spaceId) setSelectedSpaceId(spaceId);
            if (roomId) handleSelectRoom(roomId);
          }}
        />
      ) : null}

      {notice ? (
        <div className={`toast toast-${notice.tone}`} role={notice.tone === "error" ? "alert" : "status"}>
          <span className="toast-text">{notice.text}</span>
          <button
            type="button"
            className="icon-btn icon-btn-small"
            onClick={() => setNotice(null)}
            aria-label="Dismiss message"
          >
            <CloseIcon size={15} />
          </button>
        </div>
      ) : null}
    </>
  );
}
