import { hasFileExtension, isLikelyMediaPage } from "@/lib/format";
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
export async function addAsFile(url: string): Promise<void> {
  // A page without a file extension may be a video page, not a file.
  if (!hasFileExtension(url) && (await isWebPage(url))) {
    useUi.getState().openExtractor(url);
    return;
  }
  const d = await api.addDownload(url);
  useDownloads.getState().addNew(d);
  useUi.getState().toast({ kind: "info", title: "Added to queue", body: d.url });
}

/** Known video sites open on the Video screen, everything else is queued. */
export async function addAny(url: string): Promise<void> {
  if (isLikelyMediaPage(url)) useUi.getState().openExtractor(url);
  else await addAsFile(url);
}
