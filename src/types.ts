// Mirrors the serde models in core/src/model.rs and core/src/events.rs.

export interface SessionInfo {
  userId: string;
  displayName: string;
  projectUrl: string;
  deviceId: string;
}

export interface BootstrapResponse {
  configured: boolean;
  authenticated: boolean;
  session: SessionInfo | null;
  rooms: RoomSummary[];
}

export interface RoomSummary {
  id: string;
  name: string;
  topic: string | null;
  isPrivate: boolean;
  isSpace: boolean;
  inviteCode: string;
  memberCount: number;
  lastMessage: string | null;
  lastActivity: string | null;
}

export interface MemberSummary {
  userId: string;
  displayName: string;
  isOwn: boolean;
}

export type SendState = "sending" | "sent" | "failed";
export type MediaKind = "text" | "image" | "audio";

export interface Message {
  id: string;
  clientMsgId: string;
  roomId: string;
  authorId: string;
  authorName: string;
  body: string;
  createdAt: string;
  sendState: SendState;
  mediaKind: MediaKind;
  mediaPath: string | null;
  mediaDurationMs: number | null;
}

export interface RoomView {
  roomId: string;
  messages: Message[];
  members: MemberSummary[];
}

export type SyncPhase = "offline" | "connecting" | "connected" | "error";

export type CoreEvent =
  | { type: "sessionChanged"; session: SessionInfo | null }
  | { type: "syncState"; state: SyncPhase; detail: string | null }
  | { type: "roomsUpdated"; rooms: RoomSummary[] }
  | { type: "timelineUpdated"; roomId: string; messages: Message[] }
  | { type: "membersUpdated"; roomId: string; members: MemberSummary[] }
  | { type: "error"; message: string };
