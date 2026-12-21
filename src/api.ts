import { invoke } from "@tauri-apps/api/core";

import type {
  BootstrapResponse,
  RoomSummary,
  RoomView,
  ServerSummary,
  SessionInfo,
} from "./types";

// Downloaded media lives in a small cache of Blob URLs (not giant base64
// strings). Keyed by room + event; an edit does not change an attachment's id.
// The cache is capped, and the oldest entries are released first, so a long
// room can never grow memory without limit.
const MEDIA_CACHE_LIMIT = 40;
const MAX_PARALLEL_MEDIA = 3;
const mediaCache = new Map<string, string>();
const mediaInFlight = new Map<string, Promise<string>>();

function mediaKey(roomId: string, eventId: string): string {
  return `${roomId}\u0000${eventId}`;
}

function releaseMedia(url: string): void {
  try {
    URL.revokeObjectURL(url);
  } catch {
    /* nothing to release */
  }
}

export function clearMediaCache(): void {
  mediaCache.forEach(releaseMedia);
  mediaCache.clear();
  mediaInFlight.clear();
}

/** Forget one downloaded file, for example after the browser could not show it. */
export function forgetMedia(roomId: string, eventId: string): void {
  const key = mediaKey(roomId, eventId);
  const url = mediaCache.get(key);
  if (url) releaseMedia(url);
  mediaCache.delete(key);
  mediaInFlight.delete(key);
}

// Only a few downloads at once, so opening a room full of photos stays calm.
let activeMedia = 0;
const waitingMedia: Array<() => void> = [];

async function withMediaSlot<T>(task: () => Promise<T>): Promise<T> {
  if (activeMedia >= MAX_PARALLEL_MEDIA) {
    await new Promise<void>((resolve) => waitingMedia.push(resolve));
  }
  activeMedia += 1;
  try {
    return await task();
  } finally {
    activeMedia -= 1;
    waitingMedia.shift()?.();
  }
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

/**
 * Downloads an attachment and returns a `blob:` URL for it. The bytes travel
 * as raw binary, never as a base64 string.
 */
export async function fetchMedia(
  roomId: string,
  eventId: string,
  mime?: string | null,
): Promise<string> {
  const key = mediaKey(roomId, eventId);
  const cached = mediaCache.get(key);
  if (cached) {
    // Mark it as recently used.
    mediaCache.delete(key);
    mediaCache.set(key, cached);
    return cached;
  }
  const inFlight = mediaInFlight.get(key);
  if (inFlight) return inFlight;

  const request = withMediaSlot(async () => {
    const bytes = await invoke<ArrayBuffer>("get_media_bytes", { roomId, eventId });
    if (!(bytes instanceof ArrayBuffer) || bytes.byteLength === 0) {
      throw new Error("The file was empty.");
    }
    return URL.createObjectURL(
      new Blob([bytes], { type: mime || "application/octet-stream" }),
    );
  })
    .then((url) => {
      mediaCache.set(key, url);
      while (mediaCache.size > MEDIA_CACHE_LIMIT) {
        const oldest = mediaCache.keys().next().value;
        if (oldest === undefined) break;
        const oldUrl = mediaCache.get(oldest);
        if (oldUrl) releaseMedia(oldUrl);
        mediaCache.delete(oldest);
      }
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
