import { isAndroid } from "@/lib/ipc";

/** Title and advice for each backend error code of `media_probe`. */
const HELP: Record<string, { title: string; hint?: string }> = {
  ytdlp_missing: { title: "yt-dlp is not installed" },
  blocked: { title: "Address blocked", hint: "Local and private network addresses are blocked unless you allow them in Settings." },
  unsupported: { title: "No video found", hint: "Open the page of one video and paste that link. If this is a link to a file, save it directly." },
  embedded: { title: "The video may be on another website", hint: "If you know the original page of the video, paste its link instead." },
  auth_required: { title: "Sign-in required", hint: "Use the website or its official app for this content." },
  age_restricted: { title: "Age-restricted content" },
  bot_check: { title: "The site is checking for bots" },
  drm: { title: "Protected content (DRM)", hint: "Check whether the official app offers offline viewing." },
  region_locked: { title: "Not available in your country" },
  unavailable: { title: "Content unavailable", hint: "Open the link in a browser to check that it still works." },
  not_started: { title: "Not started yet" },
  refused: { title: "The site refused the request", hint: "It may only allow browsers, or block your network. Trying again later sometimes works." },
  browser_only: {
    title: "This site refused VELOCITY",
    hint: isAndroid
      ? "The Windows version of VELOCITY may be able to open this link."
      : "The yt-dlp that comes with VELOCITY may be able to open this link. If you set another one in Settings, clear its path and try again.",
  },
  rate_limited: { title: "Too many requests" },
  network: { title: "Connection problem", hint: "Check your internet connection and the address, then try again." },
  timeout: { title: "The site did not answer in time", hint: "Try again in a moment." },
  extractor: { title: "This page could not be read", hint: "Websites change often. A newer version of yt-dlp may support it again." },
};

export function errorHelp(code: string): { title: string; hint?: string } {
  return HELP[code] ?? { title: "Inspection failed" };
}

/** Errors where the link may simply be a file that is not a video. */
export const mayBeFile = (code: string) => code === "unsupported" || code === "embedded";
/** Errors that can go away without changing the link. */
export const canRetry = (code: string) => ["network", "timeout", "rate_limited", "bot_check", "refused", "extractor"].includes(code);

/** A link to one video that also names the playlist it belongs to. */
export function isVideoInPlaylist(url: string): boolean {
  try {
    const u = new URL(url);
    const youtube = /(^|\.)(youtube\.com|youtu\.be)$/.test(u.hostname);
    return youtube && u.searchParams.has("list") && (u.searchParams.has("v") || u.hostname.endsWith("youtu.be"));
  } catch {
    return false;
  }
}
