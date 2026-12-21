// Mirrors the serde models in core/src/model.rs and core/src/events.rs.

export interface SessionInfo {
  userId: string;
  displayName: string | null;
  server: string;
  deviceId: string;
}

export interface ServerSummary {
  server: string;
  name: string;
  /** "open" | "invite" | "closed" */
  registration: string;
}

export interface BootstrapResponse {
  authenticated: boolean;
  session: SessionInfo | null;
}

export interface RoomSummary {
  id: string;
  name: string;
  topic: string | null;
  avatarUrl: string | null;
  isSpace: boolean;
  isDirect: boolean;
  isEncrypted: boolean;
  unread: number;
  mentions: number;
  members: number;
  lastMessage: string | null;
  lastActivityTs: number | null;
  parentSpaceIds: string[];
}

export interface MemberSummary {
  userId: string;
  displayName: string;
  avatarUrl: string | null;
  isOwn: boolean;
}

export type AttachmentKind = "image" | "video" | "audio" | "file";
export type SendState = "sending" | "sent" | "failed";

export interface Attachment {
  kind: AttachmentKind;
  filename: string;
  mime: string | null;
  size: number | null;
  width: number | null;
  height: number | null;
}

export interface ReplyPreview {
  eventId: string;
  senderName: string;
  body: string;
  attachmentKind: AttachmentKind | null;
}

export interface Message {
  id: string;
  eventId: string | null;
  senderId: string;
  senderName: string;
  body: string;
  isEmote: boolean;
  isEdited: boolean;
  isOwn: boolean;
  timestampMs: number;
  replyTo: ReplyPreview | null;
  attachment: Attachment | null;
  sendState: SendState;
  isRedacted: boolean;
  isUndecryptable: boolean;
}

export interface RoomView {
  roomId: string;
  messages: Message[];
  members: MemberSummary[];
}

export type SyncPhase = "connecting" | "syncing" | "error";

export type CoreEvent =
  | { type: "sessionChanged"; session: SessionInfo | null }
  | { type: "syncState"; state: SyncPhase; detail: string | null }
  | { type: "roomsUpdated"; rooms: RoomSummary[] }
  | { type: "timelineUpdated"; roomId: string; messages: Message[] }
  | { type: "typing"; roomId: string; users: MemberSummary[] }
  | { type: "error"; message: string };

export type MobileTab = "spaces" | "rooms" | "chat" | "members";
export type MobileDrawer = "spaces" | "rooms" | "members" | null;
