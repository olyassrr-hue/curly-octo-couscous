import { useCallback, useEffect, useRef, useState } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

import {
  api,
  clearMediaCache,
  errorText,
  fileToBase64,
  readAudioDurationMs,
} from "./api";
import ChatPane from "./components/ChatPane";
import { CloseIcon } from "./components/Icons";
import LoginScreen from "./components/LoginScreen";
import RoomList from "./components/RoomList";
import type {
  CoreEvent,
  MemberSummary,
  Message,
  RoomSummary,
  SessionInfo,
} from "./types";
import { sortedRooms } from "./utils";

/// The one Supabase project this build talks to. Both values are public; row
/// level security in the database decides what a person can read.
const DEFAULT_PROJECT_URL = "https://ivdibqyywabamypkhgox.supabase.co";
const DEFAULT_ANON_KEY = "sb_publishable_LOVGjpwj2xq9RM0bq9atWQ_NQ80m3AH";

const POLL_MS = 3000;

function mergeMessages(local: Message[], server: Message[]): Message[] {
  const serverIds = new Set(server.map((message) => message.clientMsgId));
  const pending = local.filter(
    (message) => !serverIds.has(message.clientMsgId) && message.sendState !== "sent",
  );
  return [...server, ...pending];
}

export default function App() {
  const [booted, setBooted] = useState(false);
  const [session, setSession] = useState<SessionInfo | null>(null);
  const [rooms, setRooms] = useState<RoomSummary[]>([]);
  const [activeRoomId, setActiveRoomId] = useState<string | null>(null);
  const [messagesByRoom, setMessagesByRoom] = useState<Record<string, Message[]>>({});
  const [membersByRoom, setMembersByRoom] = useState<Record<string, MemberSummary[]>>({});
  const [notice, setNotice] = useState<string | null>(null);
  const activeRoomRef = useRef<string | null>(null);
  activeRoomRef.current = activeRoomId;

  const showNotice = useCallback((text: string) => setNotice(text), []);

  // Auto-dismiss notices.
  useEffect(() => {
    if (!notice) return undefined;
    const timer = window.setTimeout(() => setNotice(null), 6000);
    return () => window.clearTimeout(timer);
  }, [notice]);

  const loadRoom = useCallback(async (roomId: string) => {
    try {
      const view = await api.openRoom(roomId);
      if (activeRoomRef.current !== roomId) return;
      setMessagesByRoom((previous) => ({
        ...previous,
        [roomId]: mergeMessages(previous[roomId] ?? [], view.messages),
      }));
      setMembersByRoom((previous) => ({ ...previous, [roomId]: view.members }));
    } catch {
      // The next poll tries again; the room stays as it is.
    }
  }, []);

  // Listen for core events first, then restore the saved session.
  useEffect(() => {
    let disposed = false;
    let unlisten: UnlistenFn | undefined;

    function handleCoreEvent(event: CoreEvent) {
      switch (event.type) {
        case "sessionChanged":
          setSession(event.session);
          break;
        case "roomsUpdated":
          setRooms(sortedRooms(event.rooms));
          break;
        case "timelineUpdated":
          setMessagesByRoom((previous) => ({ ...previous, [event.roomId]: event.messages }));
          break;
        case "membersUpdated":
          setMembersByRoom((previous) => ({ ...previous, [event.roomId]: event.members }));
          break;
        case "error":
          showNotice(event.message);
          break;
        default:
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
        const boot = await api.bootstrap();
        if (disposed) return;
        setSession(boot.session);
        setRooms(sortedRooms(boot.rooms));
        setBooted(true);
        if (boot.authenticated) {
          const list = await api.refreshRooms();
          if (!disposed) setRooms(sortedRooms(list));
        }
      } catch (error) {
        if (disposed) return;
        showNotice(errorText(error));
        setBooted(true);
      }
    })();

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [showNotice]);

  // Poll the open room and the room list every few seconds.
  useEffect(() => {
    if (!session) return undefined;
    const timer = window.setInterval(() => {
      void api
        .refreshRooms()
        .then((list) => setRooms(sortedRooms(list)))
        .catch(() => undefined);
      const roomId = activeRoomRef.current;
      if (roomId) void loadRoom(roomId);
    }, POLL_MS);
    return () => window.clearInterval(timer);
  }, [session, loadRoom]);

  // Pick the first room once the list arrives.
  useEffect(() => {
    if (session && !activeRoomId && rooms.length > 0) {
      setActiveRoomId(rooms[0].id);
    }
  }, [session, activeRoomId, rooms]);

  // Load the room when it is selected or the selection changes.
  useEffect(() => {
    if (session && activeRoomId) void loadRoom(activeRoomId);
  }, [session, activeRoomId, loadRoom]);

  const handleLogin = useCallback(
    async (projectUrl: string, anonKey: string, displayName: string, password: string) => {
      const info = await api.signIn(projectUrl, anonKey, displayName, password);
      clearMediaCache();
      setSession(info);
      setActiveRoomId(null);
      setMessagesByRoom({});
      setMembersByRoom({});
      const list = await api.refreshRooms();
      setRooms(sortedRooms(list));
    },
    [],
  );

  const handleSignOut = useCallback(async () => {
    try {
      await api.signOut();
    } catch (error) {
      showNotice(errorText(error));
    }
    clearMediaCache();
    setSession(null);
    setRooms([]);
    setActiveRoomId(null);
    setMessagesByRoom({});
    setMembersByRoom({});
  }, [showNotice]);

  const handleCreateRoom = useCallback(
    async (name: string, topic: string, isPrivate: boolean) => {
      const room = await api.createRoom(name, topic, isPrivate, false);
      setRooms((previous) => sortedRooms([...previous.filter((item) => item.id !== room.id), room]));
      setActiveRoomId(room.id);
    },
    [],
  );

  const handleJoinRoom = useCallback(async (code: string) => {
    const room = await api.joinRoom(code);
    setRooms((previous) => sortedRooms([...previous.filter((item) => item.id !== room.id), room]));
    setActiveRoomId(room.id);
  }, []);

  const handleSend = useCallback(
    async (body: string) => {
      const roomId = activeRoomRef.current;
      if (!roomId) throw new Error("Open a room first.");
      const saved = await api.sendMessage(roomId, body);
      setMessagesByRoom((previous) => ({
        ...previous,
        [roomId]: mergeMessages(previous[roomId] ?? [], [saved]),
      }));
    },
    [],
  );

  const handleUpload = useCallback(
    async (file: File) => {
      const roomId = activeRoomRef.current;
      if (!roomId) throw new Error("Open a room first.");
      const mime = (file.type || "").toLowerCase();
      if (!mime.startsWith("image/") && !mime.startsWith("audio/")) {
        throw new Error("Pick a picture or a voice note.");
      }
      const dataBase64 = await fileToBase64(file);
      const durationMs = mime.startsWith("audio/")
        ? await readAudioDurationMs(`data:${mime};base64,${dataBase64}`)
        : null;
      const saved = await api.sendAttachment(roomId, file.name, mime, dataBase64, durationMs);
      setMessagesByRoom((previous) => ({
        ...previous,
        [roomId]: mergeMessages(previous[roomId] ?? [], [saved]),
      }));
    },
    [],
  );

  const handleRetry = useCallback(
    async (message: Message) => {
      try {
        const saved = await api.retryMessage(message.roomId, message.clientMsgId);
        setMessagesByRoom((previous) => ({
          ...previous,
          [message.roomId]: (previous[message.roomId] ?? []).map((item) =>
            item.clientMsgId === saved.clientMsgId ? saved : item,
          ),
        }));
      } catch (error) {
        showNotice(errorText(error));
      }
    },
    [showNotice],
  );

  if (!booted) {
    return (
      <div className="relay-splash">
        <span className="spinner" />
        <span>Opening Relay…</span>
      </div>
    );
  }

  const activeRoom = rooms.find((room) => room.id === activeRoomId) ?? null;

  return (
    <>
      {session ? (
        <div className="relay-shell">
          <RoomList
            rooms={rooms.filter((room) => !room.isSpace)}
            activeRoomId={activeRoomId}
            onSelectRoom={setActiveRoomId}
            onCreateRoom={handleCreateRoom}
            onJoinRoom={handleJoinRoom}
            onError={showNotice}
          />
          <ChatPane
            room={activeRoom}
            session={session}
            messages={activeRoomId ? messagesByRoom[activeRoomId] ?? [] : []}
            members={activeRoomId ? membersByRoom[activeRoomId] ?? [] : []}
            onSend={handleSend}
            onUpload={handleUpload}
            onRetry={(message) => void handleRetry(message)}
            onCopyCode={(code) => {
              void navigator.clipboard?.writeText(code).catch(() => undefined);
            }}
            onSignOut={() => void handleSignOut()}
            onError={showNotice}
          />
        </div>
      ) : (
        <LoginScreen
          defaultProjectUrl={DEFAULT_PROJECT_URL}
          defaultAnonKey={DEFAULT_ANON_KEY}
          onLogin={handleLogin}
        />
      )}

      {notice ? (
        <div className="relay-toast" role="alert">
          <span>{notice}</span>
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
