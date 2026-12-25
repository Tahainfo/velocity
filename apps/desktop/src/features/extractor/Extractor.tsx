import { useEffect, useRef, useState } from "react";
import { ArrowDownToLine, ChevronRight, Clapperboard, Loader2, Search } from "lucide-react";
import { PageHeader } from "@/components/PageHeader";
import { Button, Empty, Input, SectionTitle } from "@/components/ui/primitives";
import { displayUrl, duration, looksLikeUrl } from "@/lib/format";
import type { MediaInfo, PlaylistInfo } from "@/lib/schemas";
import { warmUp } from "@/services/addUrl";
import { api } from "@/services/api";
import { useDownloads } from "@/stores/downloads";
import { errorText, useUi } from "@/stores/ui";
import { canRetry, errorHelp, isVideoInPlaylist, mayBeFile } from "./errors";
import { FormatTable, QualityChoice, type Choice } from "./Quality";
import { PlaylistPanel } from "./PlaylistPanel";
import { PRESET_LABEL } from "./presets";

type Probe = Awaited<ReturnType<typeof api.mediaProbe>>;

/** The last answer, so that coming back to this screen does not ask the site again. */
let last: { url: string; at: number; probe: Probe } | null = null;
const REUSE_MS = 10 * 60_000;

export function Extractor() {
  const { extractorUrl, extractorRequest, extractorShare, toast, go } = useUi();
  const [url, setUrl] = useState(extractorUrl);
  const [busy, setBusy] = useState(false);
  const [info, setInfo] = useState<MediaInfo | null>(null);
  const [playlist, setPlaylist] = useState<PlaylistInfo | null>(null);
  /** the link the results on screen belong to; the field may change afterwards */
  const [inspected, setInspected] = useState("");
  const [error, setError] = useState<{ code: string; message: string } | null>(null);
  const [choice, setChoice] = useState<Choice>({ kind: "preset", preset: "best" });
  const [adding, setAdding] = useState(false);

  /** only the newest request may show its result */
  const latest = useRef(0);

  async function inspect(u = url, whole = false, reuse = false) {
    if (!looksLikeUrl(u)) return;
    const request = ++latest.current;
    setBusy(true);
    setError(null);
    setInfo(null);
    setPlaylist(null);
    setInspected(u.trim());
    try {
      const known = reuse && last && last.url === u.trim() && Date.now() - last.at < REUSE_MS ? last : null;
      const p = known?.probe ?? (await api.mediaProbe(u.trim(), whole));
      if (!known && !whole) last = { url: u.trim(), at: Date.now(), probe: p };
      if (request !== latest.current) return;
      if (p.kind === "playlist") setPlaylist(p);
      else setInfo(p);
      setChoice({ kind: "preset", preset: "best" });
    } catch (e) {
      if (request !== latest.current) return;
      const err = e as { code?: string; message?: string };
      setError({ code: err.code ?? "error", message: err.message ?? errorText(e) });
    } finally {
      if (request === latest.current) setBusy(false);
      void warmUp(); // for the next link
    }
  }

  useEffect(() => {
    if (extractorUrl) {
      setUrl(extractorUrl);
      void inspect(extractorUrl, false, true).finally(() => {
        if (extractorShare !== undefined) void api.sharedUrlDone(extractorShare);
      });
    } else {
      void warmUp();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [extractorRequest]);

  async function download() {
    if (!info) return;
    setAdding(true);
    try {
      const d = await api.addMedia(inspected, info, choice.kind === "preset" ? { preset: choice.preset } : { format: choice.format });
      useDownloads.getState().addNew(d);
      toast({ kind: "success", title: "Video queued", body: info.title });
      go("downloads");
    } catch (e) {
      toast({ kind: "error", title: "Could not queue video", body: errorText(e) });
    } finally {
      setAdding(false);
    }
  }

  async function saveAsFile() {
    try {
      const d = await api.addDownload(inspected);
      useDownloads.getState().addNew(d);
      toast({ kind: "info", title: "Added to queue", body: displayUrl(d.url) });
      go("downloads");
    } catch (e) {
      toast({ kind: "error", title: "Could not add download", body: errorText(e) });
    }
  }

  function open(u: string) {
    setUrl(u);
    void inspect(u);
  }

  const help = error && errorHelp(error.code);

  return (
    <>
      <PageHeader title="Video extractor" sub="Paste a link to a video, playlist or channel, then choose the quality." />
      <form
        className="mb-6 flex gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          void inspect();
        }}
      >
        <Input value={url} onChange={(e) => setUrl(e.target.value)} placeholder="Paste a video link" className="h-12 md:text-base" aria-label="Video URL" inputMode="url" autoCapitalize="off" spellCheck={false} />
        <Button type="submit" variant="primary" className="md:h-12" disabled={!looksLikeUrl(url) || busy}>
          {busy ? <Loader2 size={17} className="animate-spin" aria-hidden /> : <Search size={17} aria-hidden />} Inspect
        </Button>
      </form>

      {error && help && (
        <section className="mb-6 rounded-xl bg-bad-soft p-5" role="alert" data-testid="media-error">
          <h2 className="text-lg font-semibold text-bad">{help.title}</h2>
          <p className="selectable mt-1 max-w-[70ch] break-words first-letter:uppercase">{error.message}</p>
          {help.hint && <p className="mt-1 max-w-[70ch] text-muted">{help.hint}</p>}
          <div className="mt-4 flex flex-wrap gap-2 empty:hidden">
            {error.code === "ytdlp_missing" && (
              <Button size="sm" onClick={() => go("settings")}>
                Set yt-dlp path
              </Button>
            )}
            {canRetry(error.code) && (
              <Button size="sm" onClick={() => void inspect(inspected)}>
                Try again
              </Button>
            )}
            {mayBeFile(error.code) && (
              <Button size="sm" onClick={() => void saveAsFile()}>
                Save the link as a file
              </Button>
            )}
          </div>
        </section>
      )}

      {playlist && <PlaylistPanel key={inspected} list={playlist} onOpen={open} />}

      {info && isVideoInPlaylist(inspected) && (
        <div className="mb-6 flex flex-wrap items-center justify-between gap-x-4 gap-y-2 rounded-lg bg-surface p-2 pl-4">
          <span>This video is part of a playlist.</span>
          <Button size="sm" onClick={() => void inspect(inspected, true)}>
            Show the whole playlist
          </Button>
        </div>
      )}

      {!info && !playlist && !error && !busy && <Empty title="No link yet" body="VELOCITY lists only the qualities the site really offers. Protected (DRM) videos cannot be downloaded." />}

      {busy && (
        <div className="grid items-start gap-6 md:grid-cols-[minmax(0,1.1fr)_minmax(0,1fr)] md:gap-10">
          <div>
            <div className="grid aspect-video w-full animate-pulse place-items-center rounded-xl bg-surface" />
            <p className="mt-4 text-lg font-semibold" role="status">
              Reading the video page…
            </p>
            <p className="mt-1 text-muted">This usually takes a few seconds.</p>
          </div>
          <div className="space-y-2 max-md:hidden" aria-hidden>
            {[0, 1, 2, 3, 4].map((i) => (
              <div key={i} className="h-12 animate-pulse rounded-lg bg-surface" />
            ))}
          </div>
        </div>
      )}

      {info && (
        <div className="grid items-start gap-6 md:grid-cols-[minmax(0,1.1fr)_minmax(0,1fr)] md:gap-10">
          <div className="min-w-0">
            <div className="grid aspect-video place-items-center overflow-hidden rounded-xl bg-surface">
              {info.thumbnail ? <img src={info.thumbnail} alt="" className="h-full w-full object-cover" referrerPolicy="no-referrer" /> : <Clapperboard className="text-quiet" size={36} aria-hidden />}
            </div>
            <h2 className="selectable mt-4 break-words text-left text-lg font-semibold leading-snug" data-testid="media-title" dir="auto">
              {info.title}
            </h2>
            <div className="num mt-1.5 flex flex-wrap gap-x-4 gap-y-1 text-muted">
              {info.uploader && <bdi>{info.uploader}</bdi>}
              {info.durationSecs != null && <span>{duration(info.durationSecs)}</span>}
              <span>{info.extractor}</span>
              {info.subtitles.length > 0 && <span>Subtitles: {info.subtitles.slice(0, 6).join(", ")}</span>}
            </div>
            {info.isLive && <p className="mt-3 text-warn">This is a live stream. Recording may run until it ends.</p>}
          </div>

          <div className="min-w-0">
            <SectionTitle>Quality</SectionTitle>
            <QualityChoice presets={info.presets} choice={choice} onChoose={setChoice} />
            <div className="sticky bottom-0 z-10 -mx-4 mt-2 bg-bg px-4 py-3 md:static md:mx-0 md:px-0">
              <Button variant="primary" className="w-full justify-center" disabled={adding} onClick={() => void download()} data-testid="media-download">
                {adding ? <Loader2 size={17} className="animate-spin" aria-hidden /> : <ArrowDownToLine size={17} aria-hidden />}
                Download:{" "}
                {choice.kind === "preset" ? PRESET_LABEL[choice.preset] : `format ${choice.format.formatId}${choice.format.height ? `, ${choice.format.height}p` : ""}`}
              </Button>
            </div>
            <p className="text-xs text-muted">The best matching picture and sound are joined without losing quality.</p>
          </div>

          <details className="group min-w-0 border-t border-line md:col-span-2">
            <summary className="flex h-12 list-none items-center gap-2 font-medium text-muted hover:text-fg [&::-webkit-details-marker]:hidden">
              <ChevronRight size={17} className="transition-transform group-open:rotate-90" aria-hidden />
              Choose an exact format
            </summary>
            <FormatTable formats={info.formats} choice={choice} onChoose={setChoice} />
          </details>
        </div>
      )}
    </>
  );
}
