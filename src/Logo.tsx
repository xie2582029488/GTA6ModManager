import { useId } from "react";

/**
 * Our own mark, plan A "One-stroke G6": a glass tile bearing a G whose ring opens into the
 * rising stroke of a 6, drawn in one continuous line. Everything coloured is painted with the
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
          <stop offset="1" stopColor="var(--accent-2)" />
        </linearGradient>
        <linearGradient id={tile} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#1d1a2c" />
          <stop offset="1" stopColor="#0a0b12" />
        </linearGradient>
        <radialGradient id={tint} cx="0.5" cy="0.1" r="0.9">
          <stop offset="0" stopColor="var(--accent)" stopOpacity="0.24" />
          <stop offset="1" stopColor="var(--accent)" stopOpacity="0" />
        </radialGradient>
      </defs>
      <rect x="4" y="4" width="120" height="120" rx="31" fill={`url(#${tile})`} />
      <rect x="4" y="4" width="120" height="120" rx="31" fill={`url(#${tint})`} />
      <rect x="4.8" y="4.8" width="118.4" height="118.4" rx="30.2" fill="none" stroke={`url(#${stroke})`} strokeOpacity="0.55" strokeWidth="1.7" />
      <path d="M27 9.5 H101" stroke="rgb(255 255 255 / 0.14)" strokeWidth="1.3" strokeLinecap="round" />
      <g transform="translate(-4 1)" fill="none" stroke={`url(#${stroke})`} strokeWidth="10.5" strokeLinecap="round" strokeLinejoin="round">
        <path d="M99 24 C94 35 84 47 64 49 A27 27 0 1 0 91 76 L69 76" />
      </g>
    </svg>
  );
}
