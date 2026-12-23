import { useState } from "react";
import { ArrowRight, Clapperboard, Link2, Loader2 } from "lucide-react";
import { Button, Input } from "@/components/ui/primitives";
import { isLikelyMediaPage, looksLikeUrl } from "@/lib/format";
import { addAsFile } from "@/services/addUrl";
import { errorText, useUi } from "@/stores/ui";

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
      await addAsFile(submitted.trim());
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
    <form onSubmit={submit} className="flex flex-wrap items-center gap-2 w-full" aria-label="Add download">
      <div className="relative flex-1 basis-full md:basis-0">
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
      <Button type="button" variant="secondary" className="h-11 flex-1 justify-center md:flex-none" disabled={!valid || busy} onClick={() => openExtractor(url.trim())}>
        <Clapperboard size={16} /> Video
      </Button>
      <Button type="button" variant="primary" className="h-11 flex-1 justify-center md:flex-none" disabled={!valid || busy} onClick={() => void addFile()}>
        {busy ? <Loader2 size={16} className="animate-spin" /> : <ArrowRight size={16} />} Download
      </Button>
    </form>
  );
}
