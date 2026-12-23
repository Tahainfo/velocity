import { useState } from "react";
import { Download, ListVideo, Loader2 } from "lucide-react";
import { Button, Panel, Select } from "@/components/ui/primitives";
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
  return (
    <Panel className="overflow-hidden">
      <div className="p-5 flex flex-wrap items-end gap-4">
        <div className="min-w-0 flex-1 basis-64">
          <h2 className="font-semibold text-lg leading-snug selectable" data-testid="playlist-title">
            {list.title}
          </h2>
          <p className="mt-1 text-sm text-ink-300">
            {[list.uploader, `${list.entries.length} ${list.entries.length === 1 ? "item" : "items"}`, list.extractor].filter(Boolean).join(" · ")}
          </p>
          {list.truncated && (
            <p className="mt-2 text-sm text-warn-500">
              Only the first {list.entries.length} are listed{list.totalCount ? ` of ${list.totalCount}` : ""}.
            </p>
          )}
        </div>
        <label className="text-sm text-ink-300 flex items-center gap-2">
          Quality
          <Select value={preset} onChange={(e) => setPreset(e.target.value as QualityPreset)} className="h-11 w-40" aria-label="Playlist quality">
            {(Object.keys(PRESET_LABEL) as QualityPreset[]).map((p) => (
              <option key={p} value={p}>
                {PRESET_LABEL[p]}
              </option>
            ))}
          </Select>
        </label>
        <Button variant="primary" className="h-11" disabled={adding || count === 0} onClick={() => void download()} data-testid="playlist-download">
          {adding ? <Loader2 size={16} className="animate-spin" /> : <Download size={16} />}
          {count === 0 ? "Choose videos" : `Download ${count} ${count === 1 ? "video" : "videos"}`}
        </Button>
      </div>
      <div className="px-5 pb-3 flex flex-wrap items-center gap-x-6 gap-y-2 text-sm text-ink-200">
        <label className="flex items-center gap-2 cursor-pointer">
          <input
            type="checkbox"
            className="size-4 accent-volt-500"
            checked={selectable.length > 0 && count === selectable.length}
            disabled={selectable.length === 0}
            onChange={(e) => setPicked(new Set(e.target.checked ? selectable : []))}
          />
          Select all
        </label>
        <label className="flex items-center gap-2 cursor-pointer">
          <input type="checkbox" className="size-4 accent-volt-500" checked={ownFolder} onChange={(e) => setOwnFolder(e.target.checked)} />
          Save in a folder with the playlist&apos;s name
        </label>
        {preset !== "best" && preset !== "audio_only" && <span className="text-ink-400">Videos without this quality use the closest lower one, or their best.</span>}
      </div>
      <ul className="md:max-h-[520px] overflow-y-auto border-t border-ink-700/60">
        {list.entries.map((e, i) => {
          const title = e.title ?? e.url;
          return (
            <li key={i} className="border-b border-ink-700/40 last:border-0" data-testid="playlist-entry">
              {e.isPlaylist ? (
                <div className="flex items-center gap-3 px-5 py-2.5">
                  <ListVideo size={16} className="text-ink-400 shrink-0" />
                  <span className="flex-1 min-w-0 truncate text-sm">{title}</span>
                  <Button size="sm" onClick={() => onOpen(e.url)}>
                    Open list
                  </Button>
                </div>
              ) : (
                <label className={e.unavailable ? "flex items-center gap-3 px-5 py-2.5 text-ink-500" : "flex items-center gap-3 px-5 py-2.5 cursor-pointer hover:bg-ink-750/50"}>
                  <input type="checkbox" className="size-4 accent-volt-500 shrink-0" checked={picked.has(i)} disabled={e.unavailable} onChange={() => toggle(i)} />
                  <span className="w-8 text-right text-xs text-ink-400 num shrink-0">{i + 1}</span>
                  <span className="flex-1 min-w-0 truncate text-sm" title={title}>
                    {title}
                  </span>
                  {e.durationSecs != null && <span className="text-xs text-ink-300 num shrink-0">{duration(e.durationSecs)}</span>}
                </label>
              )}
            </li>
          );
        })}
      </ul>
    </Panel>
  );
}
