export function cn(...parts: Array<string | false | null | undefined>): string {
  return parts.filter(Boolean).join(" ");
}

const UNITS = ["B", "KB", "MB", "GB", "TB"];

export function bytes(n: number | null | undefined, digits = 1): string {
  if (n == null || !Number.isFinite(n)) return "—";
  let i = 0;
  let v = n;
  while (v >= 1024 && i < UNITS.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toFixed(i === 0 ? 0 : v < 10 ? digits + 1 : digits)} ${UNITS[i]}`;
}

export function speed(bps: number | null | undefined): string {
  if (!bps || bps < 1) return "0 B/s";
  return `${bytes(bps)}/s`;
}

export function mbit(bps: number | null | undefined): string {
  if (!bps) return "0";
  return ((bps * 8) / 1e6).toFixed(bps * 8 >= 1e8 ? 0 : 1);
}

export function eta(secs: number | null | undefined): string {
  if (secs == null || !Number.isFinite(secs)) return "—";
  if (secs < 1) return "<1s";
  const s = Math.round(secs);
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const r = s % 60;
  if (h) return `${h}h ${m}m`;
  if (m) return `${m}m ${r.toString().padStart(2, "0")}s`;
  return `${r}s`;
}

export function duration(secs: number | null | undefined): string {
  if (secs == null) return "—";
  const s = Math.round(secs);
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const r = s % 60;
  return h ? `${h}:${m.toString().padStart(2, "0")}:${r.toString().padStart(2, "0")}` : `${m}:${r.toString().padStart(2, "0")}`;
}

export function when(ms: number): string {
  const d = new Date(ms);
  const today = new Date();
  const same = d.toDateString() === today.toDateString();
  return same
    ? d.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" })
    : d.toLocaleDateString(undefined, { month: "short", day: "numeric", year: d.getFullYear() === today.getFullYear() ? undefined : "numeric" });
}

export function basename(p: string | null | undefined): string {
  if (!p) return "";
  const parts = p.split(/[\\/]/);
  return parts[parts.length - 1] ?? p;
}

export function hostOf(url: string): string {
  try {
    return new URL(url).host;
  } catch {
    return url;
  }
}

/** Strip query strings (may carry signed tokens) for display. */
export function displayUrl(url: string): string {
  try {
    const u = new URL(url);
    return `${u.host}${u.pathname}${u.search ? "?…" : ""}`;
  } catch {
    return url;
  }
}

export function looksLikeUrl(s: string): boolean {
  try {
    const u = new URL(s.trim());
    return u.protocol === "http:" || u.protocol === "https:";
  } catch {
    return false;
  }
}

const MEDIA_HOSTS = [
  "youtube.com",
  "youtu.be",
  "tiktok.com",
  "instagram.com",
  "facebook.com",
  "fb.watch",
  "x.com",
  "twitter.com",
  "vimeo.com",
  "reddit.com",
  "dailymotion.com",
  "twitch.tv",
];

/** Heuristic only: decides which tab a pasted URL is routed to by default. */
export function isLikelyMediaPage(url: string): boolean {
  try {
    const u = new URL(url);
    const h = u.hostname.replace(/^www\./, "");
    return MEDIA_HOSTS.some((m) => h === m || h.endsWith(`.${m}`)) || u.pathname.endsWith(".m3u8") || u.pathname.endsWith(".mpd");
  } catch {
    return false;
  }
}

/** True for ".../file.zip", false for ".../watch" or a bare site address. */
export function hasFileExtension(url: string): boolean {
  try {
    return /\.[a-z0-9]{1,8}$/i.test(new URL(url).pathname);
  } catch {
    return false;
  }
}
