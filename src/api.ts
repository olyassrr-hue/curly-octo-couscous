import { invoke } from "@tauri-apps/api/core";

import type {
  BootstrapResponse,
  Message,
  RoomSummary,
  RoomView,
  SessionInfo,
} from "./types";

/// Largest file Relay sends. The Supabase bucket stops at the same size.
export const MAX_UPLOAD_BYTES = 25 * 1024 * 1024;

// Links to stored files live one hour. Keep them a little shorter.
const signedLinks = new Map<string, { url: string; expires: number }>();

export function clearMediaCache(): void {
  signedLinks.clear();
}

export const api = {
  bootstrap: () => invoke<BootstrapResponse>("bootstrap"),
  signIn: (projectUrl: string, anonKey: string, displayName: string, password: string) =>
    invoke<SessionInfo>("sign_in", { projectUrl, anonKey, displayName, password }),
  signOut: () => invoke<void>("sign_out"),
  refreshRooms: () => invoke<RoomSummary[]>("refresh_rooms"),
  createRoom: (name: string, topic: string, isPrivate: boolean, isSpace: boolean) =>
    invoke<RoomSummary>("create_room", { request: { name, topic, isPrivate, isSpace } }),
  joinRoom: (code: string) => invoke<RoomSummary>("join_room", { code }),
  openRoom: (roomId: string) => invoke<RoomView>("open_room", { roomId }),
  sendMessage: (roomId: string, body: string) =>
    invoke<Message>("send_message", { roomId, body }),
  retryMessage: (roomId: string, clientMsgId: string) =>
    invoke<Message>("retry_message", { roomId, clientMsgId }),
  sendAttachment: (
    roomId: string,
    fileName: string,
    mime: string,
    dataBase64: string,
    durationMs: number | null,
  ) =>
    invoke<Message>("send_attachment", {
      roomId,
      fileName,
      mime,
      dataBase64,
      durationMs,
    }),
};

export async function mediaUrl(mediaPath: string): Promise<string> {
  const hit = signedLinks.get(mediaPath);
  if (hit && hit.expires > Date.now()) return hit.url;
  const url = await invoke<string>("media_url", { mediaPath });
  signedLinks.set(mediaPath, { url, expires: Date.now() + 50 * 60 * 1000 });
  return url;
}

/** Read a browser File as bare base64 (no `data:` prefix). */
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

/// The browser knows how long an audio file is; the core does not.
export function readAudioDurationMs(dataUrl: string): Promise<number | null> {
  return new Promise((resolve) => {
    const audio = new Audio();
    audio.onloadedmetadata = () => {
      resolve(Number.isFinite(audio.duration) ? Math.round(audio.duration * 1000) : null);
    };
    audio.onerror = () => resolve(null);
    audio.src = dataUrl;
  });
}

export function errorText(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return "Something went wrong. Try again.";
}
