import { invoke } from "@tauri-apps/api/core";

import type {
  BootstrapResponse,
  RoomSummary,
  RoomView,
  ServerSummary,
  SessionInfo,
} from "./types";

// One module-level cache for decrypted media data URLs. Keyed by room + event,
// because an edit does not change the event id of an attachment.
const mediaCache = new Map<string, string>();
const mediaInFlight = new Map<string, Promise<string>>();

export function clearMediaCache(): void {
  mediaCache.clear();
  mediaInFlight.clear();
}

export const api = {
  bootstrap: () => invoke<BootstrapResponse>("bootstrap"),
  serverSummary: (server: string) =>
    invoke<ServerSummary>("server_summary", { server }),
  login: (server: string, username: string, password: string) =>
    invoke<SessionInfo>("login", { server, username, password }),
  signUp: (
    server: string,
    username: string,
    password: string,
    displayName: string | null,
    inviteCode: string | null,
  ) =>
    invoke<SessionInfo>("sign_up", {
      server,
      username,
      password,
      displayName,
      inviteCode,
    }),
  logout: () => invoke<void>("logout"),
  openRoom: (roomId: string) => invoke<RoomView>("open_room", { roomId }),
  loadOlder: (roomId: string) => invoke<boolean>("load_older", { roomId }),
  sendMessage: (roomId: string, body: string, replyTo: string | null) =>
    invoke<void>("send_message", { roomId, body, replyTo }),
  editMessage: (roomId: string, eventId: string, body: string) =>
    invoke<void>("edit_message", { roomId, eventId, body }),
  sendTyping: (roomId: string, typing: boolean) =>
    invoke<void>("send_typing", { roomId, typing }),
  sendAttachment: (
    roomId: string,
    filename: string,
    mime: string,
    dataBase64: string,
  ) =>
    invoke<void>("send_attachment", { roomId, filename, mime, dataBase64 }),
  markRoomRead: (roomId: string) =>
    invoke<void>("mark_room_read", { roomId }),
  deleteMessage: (roomId: string, eventId: string) =>
    invoke<void>("delete_message", { roomId, eventId }),
  createSpace: (name: string, isPublic: boolean) =>
    invoke<string>("create_space", { name, public: isPublic }),
  createRoom: (
    name: string,
    topic: string | null,
    spaceId: string | null,
    isPublic: boolean,
  ) => invoke<string>("create_room", { name, topic, spaceId, public: isPublic }),
  startDirect: (userId: string) => invoke<string>("start_direct", { userId }),
  discover: () => invoke<RoomSummary[]>("discover"),
  joinRoom: (roomId: string) => invoke<void>("join_room", { roomId }),
  leaveRoom: (roomId: string) => invoke<void>("leave_room", { roomId }),
  inviteUser: (roomId: string, userId: string) =>
    invoke<void>("invite_user", { roomId, userId }),
};

export async function fetchMedia(roomId: string, eventId: string): Promise<string> {
  const key = `${roomId}\u0000${eventId}`;
  const cached = mediaCache.get(key);
  if (cached) return cached;
  const inFlight = mediaInFlight.get(key);
  if (inFlight) return inFlight;

  const request = invoke<string>("get_media", { roomId, eventId })
    .then((url) => {
      mediaCache.set(key, url);
      return url;
    })
    .finally(() => {
      mediaInFlight.delete(key);
    });
  mediaInFlight.set(key, request);
  return request;
}

/** Read a browser File as bare base64 (no data: prefix). */
export function fileToBase64(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = () => reject(new Error("Could not read the selected file."));
    reader.onload = () => {
      const result = String(reader.result ?? "");
      const comma = result.indexOf(",");
      resolve(comma >= 0 ? result.slice(comma + 1) : result);
    };
    reader.readAsDataURL(file);
  });
}

export function errorText(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return "Something went wrong. Try again.";
}
