import type { RoomSummary, SessionInfo } from "./types";

export const MAX_UPLOAD_BYTES = 25 * 1024 * 1024;

export function localpart(userId: string): string {
  const match = /^@([^:]+):/.exec(userId);
  return match ? match[1] : userId;
}

export function initials(name: string): string {
  const words = name
    .replace(/^[@#]/, "")
    .split(/[\s._-]+/)
    .filter(Boolean);
  if (words.length === 0) return "?";
  const first = words[0][0] ?? "";
  const last = words.length > 1 ? words[words.length - 1][0] ?? "" : "";
  return (first + last).toUpperCase().slice(0, 2);
}

/** Stable, readable avatar gradient chosen from a name or id. */
export function avatarHue(seed: string): number {
  let hash = 0;
  for (let i = 0; i < seed.length; i++) {
    hash = (hash * 31 + seed.charCodeAt(i)) | 0;
  }
  return Math.abs(hash) % 360;
}

export function formatBytes(bytes: number | null): string {
  if (bytes === null || bytes === undefined) return "";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(bytes < 10240 ? 1 : 0)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export function formatTime(timestampMs: number): string {
  return new Date(timestampMs).toLocaleTimeString([], {
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function formatDayLabel(timestampMs: number): string {
  const date = new Date(timestampMs);
  const today = new Date();
  const yesterday = new Date();
  yesterday.setDate(today.getDate() - 1);
  if (date.toDateString() === today.toDateString()) return "Today";
  if (date.toDateString() === yesterday.toDateString()) return "Yesterday";
  return date.toLocaleDateString([], {
    weekday: "long",
    month: "short",
    day: "numeric",
    year: date.getFullYear() === today.getFullYear() ? undefined : "numeric",
  });
}

export function formatFullTime(timestampMs: number): string {
  const date = new Date(timestampMs);
  return `${formatDayLabel(timestampMs)} at ${date.toLocaleTimeString([], {
    hour: "2-digit",
    minute: "2-digit",
  })}`;
}

export function sameDay(a: number, b: number): boolean {
  return new Date(a).toDateString() === new Date(b).toDateString();
}

export function sessionLabel(session: SessionInfo): string {
  return session.displayName?.trim() || localpart(session.userId);
}

/** Spaces first (from core), non-space rooms grouped for the channel list. */
export function splitRooms(rooms: RoomSummary[]): {
  spaces: RoomSummary[];
  joined: RoomSummary[];
} {
  const spaces: RoomSummary[] = [];
  const joined: RoomSummary[] = [];
  for (const room of rooms) {
    if (room.isSpace) spaces.push(room);
    else joined.push(room);
  }
  return { spaces, joined };
}

export function roomsForSpace(
  joined: RoomSummary[],
  spaceId: string | null,
): RoomSummary[] {
  if (spaceId === null) return joined;
  return joined.filter((room) => room.parentSpaceIds.includes(spaceId));
}

export function typingLabel(names: string[]): string {
  if (names.length === 0) return "";
  if (names.length === 1) return `${names[0]} is typing`;
  if (names.length === 2) return `${names[0]} and ${names[1]} are typing`;
  return `${names[0]} and ${names.length - 1} others are typing`;
}
