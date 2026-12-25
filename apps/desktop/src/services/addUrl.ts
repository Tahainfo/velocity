import { displayUrl, hasFileExtension, isLikelyMediaPage } from "@/lib/format";
import { api } from "@/services/api";
import { useDownloads } from "@/stores/downloads";
import { useUi } from "@/stores/ui";

/** Best effort: when the check fails or is slow, the link is added as a file. */
async function isWebPage(url: string): Promise<boolean> {
  const check = api.inspect(url).then((i) => i.contentType?.startsWith("text/html") ?? false);
  const slow = new Promise<boolean>((r) => setTimeout(() => r(false), 6000));
  return Promise.race([check, slow]).catch(() => false);
}

/** Queue a link as a file; a web page goes to the Video screen instead. */
export async function addAsFile(url: string, sharedId?: number): Promise<void> {
  // A page without a file extension may be a video page, not a file.
  if (!hasFileExtension(url) && (await isWebPage(url))) {
    useUi.getState().openExtractor(url, sharedId);
    return;
  }
  const d = await api.addDownload(url);
  if (sharedId !== undefined) void api.sharedUrlDone(sharedId);
  useDownloads.getState().addNew(d);
  useUi.getState().toast({ kind: "info", title: "Added to queue", body: displayUrl(d.url) });
}

/**
 * Known video sites open on the Video screen, everything else is queued.
 * `sharedId`: the link came from another app and is to be reported as done.
 */
export async function addAny(url: string, sharedId?: number): Promise<void> {
  if (isLikelyMediaPage(url)) {
    useUi.getState().openExtractor(url, sharedId);
    return;
  }
  try {
    await addAsFile(url, sharedId);
  } catch (e) {
    // the same link would only fail again
    if (sharedId !== undefined) await api.sharedUrlDone(sharedId);
    throw e;
  }
}

/** Load yt-dlp before it is needed. Only saves time, so a failure does not matter. */
export const warmUp = () => api.mediaWarmUp().catch(() => {});
