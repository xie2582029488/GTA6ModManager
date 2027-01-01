import { useId } from "react";

/**
 * Our own mark: a glass tile bearing the G6 monogram. Everything coloured is painted with the
 * accent variables, so the mark changes with the theme picked in Settings, Look and sound.
 */
export function Logo({ size = 24, className, title }: { size?: number; className?: string; title?: string }) {
  const uid = useId().replace(/[^a-zA-Z0-9]/g, "");
  const stroke = `lg-s-${uid}`;
  const tile = `lg-t-${uid}`;
  const tint = `lg-c-${uid}`;
  return (
    <svg
      className={className ? `logo ${className}` : "logo"}
      width={size}
      height={size}
      viewBox="0 0 128 128"
      role={title ? "img" : undefined}
      aria-label={title}
      aria-hidden={title ? undefined : true}
      data-tauri-drag-region={className?.includes("tb-logo") ? true : undefined}
    >
      <defs>
        <linearGradient id={stroke} x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="var(--accent)" />
          <stop offset="0.5" stopColor="var(--accent-2)" />
          <stop offset="1" stopColor="var(--accent)" />
        </linearGradient>
        <linearGradient id={tile} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#1c1638" />
          <stop offset="1" stopColor="#0b1024" />
        </linearGradient>
        <radialGradient id={tint} cx="0.5" cy="0.18" r="0.8">
          <stop offset="0" stopColor="var(--accent)" stopOpacity="0.42" />
          <stop offset="1" stopColor="var(--accent)" stopOpacity="0" />
        </radialGradient>
      </defs>
      <rect x="4" y="4" width="120" height="120" rx="30" fill={`url(#${tile})`} />
      <rect x="4" y="4" width="120" height="120" rx="30" fill={`url(#${tint})`} />
      <rect x="4" y="4" width="120" height="120" rx="30" fill="none" stroke={`url(#${stroke})`} strokeOpacity="0.75" strokeWidth="3.5" />
      <g fill="none" stroke={`url(#${stroke})`} strokeWidth="13" strokeLinecap="round" strokeLinejoin="round">
        <path d="M66 45.5 A24.5 24.5 0 1 0 67.5 79 L67.5 65.5 L51 65.5" />
        <path d="M108 40 C92 46 78 60 78 78" />
        <circle cx="92" cy="78" r="16" />
      </g>
    </svg>
  );
}
