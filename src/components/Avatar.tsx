import type { CSSProperties } from "react";

import { avatarHue, initials } from "../utils";

interface AvatarProps {
  name: string;
  seed?: string;
  size?: "xs" | "sm" | "md" | "lg" | "xl";
  square?: boolean;
  className?: string;
}

export default function Avatar({
  name,
  seed,
  size = "md",
  square = false,
  className = "",
}: AvatarProps) {
  const hue = avatarHue(seed ?? name);
  const style: CSSProperties = {
    background: `linear-gradient(140deg, hsl(${hue} 62% 56%), hsl(${(hue + 38) % 360} 58% 38%))`,
  };
  return (
    <span
      className={`avatar avatar-${size} ${square ? "avatar-square" : ""} ${className}`}
      style={style}
      aria-hidden="true"
    >
      {initials(name)}
    </span>
  );
}
