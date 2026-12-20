import type { Message, RoomSummary, SessionInfo } from "./types";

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

/** Stable, readable avatar colour chosen from a name or id. */
export function avatarHue(seed: string): number {
  let hash = 0;
  for (let i = 0; i < seed.length; i++) {
    hash = (hash * 31 + seed.charCodeAt(i)) | 0;
  }
  return Math.abs(hash) % 360;
}

export function dateOf(iso: string | null): Date | null {
  if (!iso) return null;
  const date = new Date(iso);
  return Number.isNaN(date.getTime()) ? null : date;
}

export function formatTime(iso: string): string {
  const date = dateOf(iso);
  if (!date) return "";
  return date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

export function formatDayLabel(iso: string): string {
  const date = dateOf(iso);
  if (!date) return "";
  const today = new Date();
  const yesterday = new Date();
  yesterday.setDate(today.getDate() - 1);
  if (date.toDateString() === today.toDateString()) return "Today";
  if (date.toDateString() === yesterday.toDateString()) return "Yesterday";
  return date.toLocaleDateString([], {
    weekday: "long",
    month: "short",
    day: "numeric",
  });
}

export function sameDay(a: string, b: string): boolean {
  const first = dateOf(a);
  const second = dateOf(b);
  if (!first || !second) return true;
  return first.toDateString() === second.toDateString();
}

export function sessionLabel(session: SessionInfo): string {
  return session.displayName?.trim() || "Me";
}

export function durationText(ms: number | null): string {
  const seconds = Math.max(0, Math.round((ms ?? 0) / 1000));
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
}

/** Short line under a room name in the list. */
export function roomPreview(room: RoomSummary): string {
  if (room.lastMessage && room.lastMessage.trim().length > 0) {
    const text = room.lastMessage.replace(/\s+/g, " ").trim();
    return text.length > 64 ? `${text.slice(0, 64)}…` : text;
  }
  return room.topic?.trim() || "No messages yet";
}

export function messageSummary(message: Message): string {
  if (message.body.trim().length > 0) return message.body;
  if (message.mediaKind === "image") return "Picture";
  if (message.mediaKind === "audio") return "Voice note";
  return "Message";
}

export function sortedRooms(rooms: RoomSummary[]): RoomSummary[] {
  return [...rooms].sort((left, right) => {
    const leftTime = dateOf(left.lastActivity)?.getTime() ?? 0;
    const rightTime = dateOf(right.lastActivity)?.getTime() ?? 0;
    if (leftTime !== rightTime) return rightTime - leftTime;
    return left.name.localeCompare(right.name);
  });
}
