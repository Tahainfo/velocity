import { useEffect, useMemo, useRef, useState } from "react";
import { AudioLines, Clapperboard, Download, Loader2, Search, ShieldAlert } from "lucide-react";
import { PageHeader } from "@/app/App";
import { Button, Empty, Input, Panel, SectionTitle } from "@/components/ui/primitives";
import { bytes, cn, duration, looksLikeUrl } from "@/lib/format";
import type { MediaFormat, MediaInfo, PlaylistInfo, QualityPreset } from "@/lib/schemas";
import { warmUp } from "@/services/addUrl";
import { api } from "@/services/api";
import { useDownloads } from "@/stores/downloads";
import { errorText, useUi } from "@/stores/ui";
import { canRetry, errorHelp, isVideoInPlaylist, mayBeFile } from "./errors";
import { PlaylistPanel } from "./PlaylistPanel";
import { PRESET_LABEL } from "./presets";

type Choice = { kind: "preset"; preset: QualityPreset } | { kind: "format"; format: MediaFormat };

function codec(c: string | null) {
  if (!c || c === "none") return null;
  return c.split(".")[0];
}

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

  const formats = useMemo(
    () =>
      (info?.formats ?? [])
        .filter((f) => f.hasVideo || f.hasAudio)
        .sort((a, b) => (b.height ?? 0) - (a.height ?? 0) || (b.tbr ?? 0) - (a.tbr ?? 0)),
    [info],
  );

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
      toast({ kind: "info", title: "Added to queue", body: d.url });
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
      <PageHeader title="Video extractor" sub="Paste a video or playlist link, choose the quality, download. Powered by yt-dlp + FFmpeg." />
      <Panel className="p-4 mb-5">
        <form
          className="flex gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            void inspect();
          }}
        >
          <Input value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https://… video, playlist, channel or .m3u8" className="h-11" aria-label="Video URL" spellCheck={false} />
          <Button type="submit" variant="primary" className="h-11" disabled={!looksLikeUrl(url) || busy}>
            {busy ? <Loader2 size={16} className="animate-spin" /> : <Search size={16} />} Inspect
          </Button>
        </form>
      </Panel>

      {error && help && (
        <Panel className="p-5 mb-5 border-bad-500/30" role="alert" data-testid="media-error">
          <div className="flex gap-3">
            <ShieldAlert className="text-bad-500 shrink-0" size={20} />
            <div>
              <p className="font-medium">{help.title}</p>
              <p className="text-sm text-ink-200 mt-1 selectable first-letter:uppercase">{error.message}</p>
              {help.hint && <p className="text-sm text-ink-300 mt-1">{help.hint}</p>}
              <div className="flex gap-2 mt-3 empty:hidden">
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
            </div>
          </div>
        </Panel>
      )}

      {playlist && <PlaylistPanel key={inspected} list={playlist} onOpen={open} />}

      {info && isVideoInPlaylist(inspected) && (
        <Panel className="px-5 py-3 mb-5 flex items-center justify-between gap-4 text-sm">
          <span>This video is part of a playlist.</span>
          <Button size="sm" onClick={() => void inspect(inspected, true)}>
            Show the whole playlist
          </Button>
        </Panel>
      )}

      {!info && !playlist && !error && !busy && <Empty icon={<Clapperboard size={20} />} title="Paste a video link" body="Only formats the site actually offers are shown. DRM-protected content is never downloaded." />}
      {busy && (
        <Panel className="p-10 grid place-items-center text-ink-300 text-sm">
          <Loader2 className="animate-spin mb-3" /> Asking the extractor…
        </Panel>
      )}

      {info && (
        <div className="grid md:grid-cols-[minmax(0,1fr)_minmax(0,1.25fr)] gap-5 items-start">
          <Panel className="overflow-hidden">
            <div className="aspect-video bg-ink-950 grid place-items-center">
              {info.thumbnail ? <img src={info.thumbnail} alt="" className="h-full w-full object-cover" referrerPolicy="no-referrer" /> : <Clapperboard className="text-ink-500" size={36} />}
            </div>
            <div className="p-5">
              <h2 className="font-semibold text-lg leading-snug selectable" data-testid="media-title">
                {info.title}
              </h2>
              <div className="mt-2 text-sm text-ink-300 flex flex-wrap gap-x-4 gap-y-1 num">
                {info.uploader && <span>{info.uploader}</span>}
                <span>{duration(info.durationSecs)}</span>
                <span>{info.extractor}</span>
                {info.subtitles.length > 0 && <span>subtitles: {info.subtitles.slice(0, 6).join(", ")}</span>}
              </div>
              {info.isLive && <p className="mt-3 text-sm text-warn-500">This is a live stream; recording may run until it ends.</p>}
              <Button variant="primary" className="mt-5 w-full justify-center h-11" disabled={adding} onClick={() => void download()} data-testid="media-download">
                {adding ? <Loader2 size={16} className="animate-spin" /> : <Download size={16} />}
                Download{" "}
                {choice.kind === "preset" ? PRESET_LABEL[choice.preset] : `format ${choice.format.formatId}${choice.format.height ? ` · ${choice.format.height}p` : ""}`}
              </Button>
            </div>
          </Panel>

          <div className="space-y-5">
            <Panel className="p-5">
              <SectionTitle>Quality</SectionTitle>
              <div className="flex flex-wrap gap-2" role="radiogroup" aria-label="Quality preset">
                {info.presets.map((p) => {
                  const on = choice.kind === "preset" && choice.preset === p;
                  return (
                    <button
                      key={p}
                      role="radio"
                      aria-checked={on}
                      onClick={() => setChoice({ kind: "preset", preset: p })}
                      className={cn(
                        "h-9 px-3.5 rounded-[9px] text-sm border transition-colors inline-flex items-center gap-1.5",
                        on ? "border-volt-500 bg-volt-500/12 text-ink-100" : "border-ink-600 bg-ink-850 text-ink-200 hover:border-ink-500",
                      )}
                    >
                      {p === "audio_only" && <AudioLines size={14} />}
                      {PRESET_LABEL[p]}
                    </button>
                  );
                })}
              </div>
              <p className="text-xs text-ink-400 mt-3">Presets pick the best matching video and audio and merge them without re-encoding.</p>
            </Panel>

            <Panel className="overflow-hidden">
              <div className="px-5 pt-4">
                <SectionTitle>All formats ({formats.length})</SectionTitle>
              </div>
              <div className="max-h-[380px] overflow-auto">
                <table className="w-full text-sm num">
                  <thead className="text-[11px] uppercase tracking-wider text-ink-400 sticky top-0 bg-ink-800">
                    <tr>
                      <th className="text-left font-medium px-5 py-2">ID</th>
                      <th className="text-left font-medium py-2">Resolution</th>
                      <th className="text-left font-medium py-2">Codecs</th>
                      <th className="text-left font-medium py-2">Container</th>
                      <th className="text-right font-medium py-2 pr-5">Size</th>
                    </tr>
                  </thead>
                  <tbody>
                    {formats.map((f) => {
                      const on = choice.kind === "format" && choice.format.formatId === f.formatId;
                      return (
                        <tr
                          key={f.formatId}
                          onClick={() => setChoice({ kind: "format", format: f })}
                          className={cn("cursor-pointer border-t border-ink-700/60", on ? "bg-volt-500/10" : "hover:bg-ink-750/50")}
                          aria-selected={on}
                        >
                          <td className="px-5 py-2 font-mono text-xs text-ink-300">{f.formatId}</td>
                          <td className="py-2">{f.hasVideo ? (f.height ? `${f.height}p${f.fps && f.fps > 30 ? Math.round(f.fps) : ""}` : "video") : <span className="text-iris-400">audio</span>}</td>
                          <td className="py-2 text-ink-300">{[codec(f.vcodec), codec(f.acodec)].filter(Boolean).join(" + ") || "—"}</td>
                          <td className="py-2 text-ink-300">{f.ext ?? "—"}</td>
                          <td className="py-2 pr-5 text-right text-ink-300">{f.filesize ? bytes(f.filesize) : "—"}</td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            </Panel>
          </div>
        </div>
      )}
    </>
  );
}
