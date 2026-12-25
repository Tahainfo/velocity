import { useState } from "react";
import { ArrowDownToLine, ListVideo, Loader2 } from "lucide-react";
import { Button, Checkbox, Select } from "@/components/ui/primitives";
import { duration } from "@/lib/format";
import type { PlaylistInfo, QualityPreset } from "@/lib/schemas";
import { api } from "@/services/api";
import { errorText, useUi } from "@/stores/ui";
import { PRESET_LABEL } from "./presets";

/** Choose videos of a playlist and queue them all with one quality. */
export function PlaylistPanel({ list, onOpen }: { list: PlaylistInfo; onOpen: (url: string) => void }) {
  const { toast, go } = useUi();
  const selectable = list.entries.flatMap((e, i) => (e.unavailable || e.isPlaylist ? [] : [i]));
  const [picked, setPicked] = useState<Set<number>>(() => new Set(selectable));
  const [preset, setPreset] = useState<QualityPreset>("best");
  const [ownFolder, setOwnFolder] = useState(true);
  const [adding, setAdding] = useState(false);

  const toggle = (i: number) =>
    setPicked((s) => {
      const n = new Set(s);
      if (!n.delete(i)) n.add(i);
      return n;
    });

  async function download() {
    setAdding(true);
    try {
      const entries = list.entries.filter((_, i) => picked.has(i));
      const r = await api.addMediaBatch(entries, preset, ownFolder ? list.title : null);
      if (r.failed.length > 0) {
        toast({ kind: "error", title: `${r.added} queued, ${r.failed.length} could not be added`, body: r.failed[0]!.message });
      } else {
        toast({ kind: "success", title: `${r.added} ${r.added === 1 ? "video" : "videos"} queued`, body: list.title });
      }
      if (r.added > 0) go("downloads");
    } catch (e) {
      toast({ kind: "error", title: "Could not queue the playlist", body: errorText(e) });
    } finally {
      setAdding(false);
    }
  }

  const count = picked.size;
  const option = "flex min-h-11 cursor-pointer items-center gap-3 md:min-h-9";
  return (
    <section>
      <h2 className="selectable break-words text-lg font-semibold leading-snug" data-testid="playlist-title" dir="auto">
        {list.title}
      </h2>
      <div className="mt-1 flex flex-wrap gap-x-4 text-muted">
        {list.uploader && <bdi>{list.uploader}</bdi>}
        <span>{list.entries.length === 1 ? "1 item" : `${list.entries.length} items`}</span>
        <span>{list.extractor}</span>
      </div>
      {list.truncated && (
        <p className="mt-2 text-warn">
          Only the first {list.entries.length} are listed{list.totalCount ? ` of ${list.totalCount}` : ""}.
        </p>
      )}

      <div className="sticky top-0 z-10 -mx-4 mt-3 flex flex-wrap items-center gap-2 bg-bg px-4 py-3 md:mx-0 md:px-0">
        <Select value={preset} onChange={(e) => setPreset(e.target.value as QualityPreset)} className="h-12 min-w-0 flex-1 md:h-11 md:w-48 md:flex-none" aria-label="Playlist quality">
          {(Object.keys(PRESET_LABEL) as QualityPreset[]).map((p) => (
            <option key={p} value={p}>
              {PRESET_LABEL[p]}
            </option>
          ))}
        </Select>
        <Button variant="primary" className="flex-1 justify-center md:flex-none" disabled={adding || count === 0} onClick={() => void download()} data-testid="playlist-download">
          {adding ? <Loader2 size={17} className="animate-spin" aria-hidden /> : <ArrowDownToLine size={17} aria-hidden />}
          {count === 0 ? "Choose videos" : `Download ${count} ${count === 1 ? "video" : "videos"}`}
        </Button>
      </div>
      {preset !== "best" && preset !== "audio_only" && <p className="text-xs text-muted">Videos without this quality use the closest lower one, or their best.</p>}

      <div className="flex flex-wrap gap-x-8 pb-2">
        <label className={option}>
          <Checkbox checked={selectable.length > 0 && count === selectable.length} disabled={selectable.length === 0} onChange={(e) => setPicked(new Set(e.target.checked ? selectable : []))} />
          Select all
        </label>
        <label className={option}>
          <Checkbox checked={ownFolder} onChange={(e) => setOwnFolder(e.target.checked)} />
          Save in a folder with the playlist&apos;s name
        </label>
      </div>
      <ul>
        {list.entries.map((e, i) => {
          const title = e.title ?? e.url;
          return (
            <li key={i} className="border-t border-line" data-testid="playlist-entry">
              {e.isPlaylist ? (
                <div className="flex min-h-12 items-center gap-3">
                  <ListVideo size={18} className="shrink-0 text-muted" aria-hidden />
                  <span className="min-w-0 flex-1 truncate text-left" dir="auto">{title}</span>
                  <Button size="sm" onClick={() => onOpen(e.url)}>
                    Open list
                  </Button>
                </div>
              ) : (
                <label className={e.unavailable ? "flex min-h-12 items-center gap-3 text-quiet" : "flex min-h-12 cursor-pointer items-center gap-3 hover:bg-surface"}>
                  <Checkbox checked={picked.has(i)} disabled={e.unavailable} onChange={() => toggle(i)} />
                  <span className="num w-7 shrink-0 text-right text-xs text-quiet">{i + 1}</span>
                  <span className="min-w-0 flex-1 truncate text-left" title={title} dir="auto">
                    {title}
                  </span>
                  {e.unavailable && <span className="shrink-0 text-xs">Unavailable</span>}
                  {e.durationSecs != null && <span className="num shrink-0 text-xs text-muted">{duration(e.durationSecs)}</span>}
                </label>
              )}
            </li>
          );
        })}
      </ul>
    </section>
  );
}
