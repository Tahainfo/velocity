import { useState } from "react";
import { ArrowRight, Clapperboard, Link2, Loader2 } from "lucide-react";
import { Button, Input } from "@/components/ui/primitives";
import { api } from "@/services/api";
import { hasFileExtension, isLikelyMediaPage, looksLikeUrl } from "@/lib/format";
import { errorText, useUi } from "@/stores/ui";
import { useDownloads } from "@/stores/downloads";

/** Best effort: when the check fails or is slow, the link is added as a file. */
async function isWebPage(url: string): Promise<boolean> {
  const check = api.inspect(url).then((i) => i.contentType?.startsWith("text/html") ?? false);
  const slow = new Promise<boolean>((r) => setTimeout(() => r(false), 6000));
  return Promise.race([check, slow]).catch(() => false);
}

/** Paste a URL: direct files are queued, media pages open the extractor. */
export function AddUrlBar({ autoFocus }: { autoFocus?: boolean }) {
  const [url, setUrl] = useState("");
  const [busy, setBusy] = useState(false);
  const { toast, openExtractor } = useUi();

  const valid = looksLikeUrl(url);

  async function addFile() {
    if (!valid || busy) return;
    const submitted = url;
    setBusy(true);
    try {
      // A page without a file extension may be a video page, not a file.
      if (!hasFileExtension(submitted) && (await isWebPage(submitted.trim()))) {
        setUrl((current) => (current === submitted ? "" : current));
        openExtractor(submitted.trim());
        return;
      }
      const d = await api.addDownload(submitted.trim());
      useDownloads.getState().addNew(d);
      toast({ kind: "info", title: "Added to queue", body: d.url });
      // keep a new URL the user typed while this one was being added
      setUrl((current) => (current === submitted ? "" : current));
    } catch (e) {
      toast({ kind: "error", title: "Could not add download", body: errorText(e) });
    } finally {
      setBusy(false);
    }
  }

  function submit(e: React.FormEvent) {
    e.preventDefault();
    if (!valid) return;
    if (isLikelyMediaPage(url)) openExtractor(url.trim());
    else void addFile();
  }

  return (
    <form onSubmit={submit} className="flex items-center gap-2 w-full" aria-label="Add download">
      <div className="relative flex-1">
        <Link2 size={16} className="absolute left-3 top-1/2 -translate-y-1/2 text-ink-400" />
        <Input
          autoFocus={autoFocus}
          value={url}
          onChange={(e) => setUrl(e.target.value)}
          placeholder="Paste a file or video URL…"
          className="pl-9 h-11"
          aria-label="URL"
          spellCheck={false}
        />
      </div>
      <Button type="button" variant="secondary" className="h-11" disabled={!valid || busy} onClick={() => openExtractor(url.trim())}>
        <Clapperboard size={16} /> Video
      </Button>
      <Button type="button" variant="primary" className="h-11" disabled={!valid || busy} onClick={() => void addFile()}>
        {busy ? <Loader2 size={16} className="animate-spin" /> : <ArrowRight size={16} />} Download
      </Button>
    </form>
  );
}
