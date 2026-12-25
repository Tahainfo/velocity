import { useState } from "react";
import { ArrowDownToLine, Clapperboard, Loader2 } from "lucide-react";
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
    <form onSubmit={submit} className="mb-6 flex w-full flex-wrap items-center gap-2" aria-label="Add download">
      <Input
        autoFocus={autoFocus}
        value={url}
        onChange={(e) => setUrl(e.target.value)}
        placeholder="Paste a file or video link"
        className="h-12 flex-1 basis-full md:basis-0 md:text-base"
        aria-label="URL"
        inputMode="url"
        autoCapitalize="off"
        spellCheck={false}
      />
      <Button type="button" className="flex-1 justify-center md:h-12 md:flex-none" disabled={!valid || busy} onClick={() => openExtractor(url.trim())}>
        <Clapperboard size={17} aria-hidden /> Video
      </Button>
      <Button type="button" variant="primary" className="flex-1 justify-center md:h-12 md:flex-none" disabled={!valid || busy} onClick={() => void addFile()}>
        {busy ? <Loader2 size={17} className="animate-spin" aria-hidden /> : <ArrowDownToLine size={17} aria-hidden />} Download
      </Button>
    </form>
  );
}
