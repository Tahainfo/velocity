import { memo, useState } from "react";
import { ExternalLink, File, FileArchive, FileAudio, FileImage, FileVideo, FolderOpen, Pause, Play, RotateCcw, Square, Trash2, Zap } from "lucide-react";
import { IconButton, Modal, Button, ProgressBar, StateBadge } from "@/components/ui/primitives";
import { bytes, cn, displayUrl, eta, speed } from "@/lib/format";
import type { DownloadView } from "@/lib/schemas";
import { displayName, isRunning, progressOf } from "@/stores/downloads";
import { isAndroid } from "@/lib/ipc";
import { api } from "@/services/api";
import { errorText, useUi } from "@/stores/ui";

function iconFor(name: string, kind: string) {
  const ext = name.split(".").pop()?.toLowerCase() ?? "";
  if (kind === "media" || ["mp4", "mkv", "webm", "mov", "avi", "m4v", "ts"].includes(ext)) return FileVideo;
  if (["mp3", "m4a", "flac", "wav", "opus", "ogg", "aac"].includes(ext)) return FileAudio;
  if (["zip", "7z", "rar", "gz", "xz", "tar", "iso", "zst"].includes(ext)) return FileArchive;
  if (["png", "jpg", "jpeg", "gif", "webp", "avif"].includes(ext)) return FileImage;
  return File;
}

export const DownloadRow = memo(function DownloadRow({ d, compact }: { d: DownloadView; compact?: boolean }) {
  const toast = useUi((s) => s.toast);
  const [confirm, setConfirm] = useState(false);
  const name = displayName(d);
  const Icon = iconFor(name, d.kind);
  const { done, total, pct } = progressOf(d);
  const running = isRunning(d.state);
  const live = d.live;

  const act = (f: () => Promise<unknown>, what: string) => () =>
    f().catch((e) => toast({ kind: "error", title: `Could not ${what}`, body: errorText(e) }));

  return (
    <div className={cn("group grid grid-cols-[40px_minmax(0,1fr)] md:grid-cols-[40px_minmax(0,1fr)_auto] items-start md:items-center gap-x-3 gap-y-1 md:gap-4 px-4 py-3.5 border-b border-ink-700/60 last:border-0 hover:bg-ink-750/40 transition-colors")} data-testid="download-row" data-state={d.state}>
      <div className="h-10 w-10 rounded-xl overflow-hidden bg-ink-750 border border-ink-600 grid place-items-center text-ink-300">
        {d.thumbnail ? <img src={d.thumbnail} alt="" className="h-full w-full object-cover" referrerPolicy="no-referrer" /> : <Icon size={18} />}
      </div>

      <div className="min-w-0">
        <div className="flex items-center gap-2 min-w-0">
          <p className="truncate font-medium text-[14px] text-ink-100 selectable" title={name}>
            {name}
          </p>
          <StateBadge state={d.state} />
          {d.kind === "media" && <span className="text-[10px] uppercase tracking-wider text-iris-400 font-semibold">video</span>}
        </div>
        <div className="mt-2">
          <ProgressBar pct={pct ?? (running ? null : 0)} live={running && d.state === "downloading"} />
        </div>
        <div className="mt-1.5 flex items-center gap-x-4 gap-y-1 flex-wrap text-xs text-ink-300 num">
          <span>
            {bytes(done)} {total != null && <>/ {bytes(total)}</>}
            {pct != null && d.state !== "completed" && <span className="text-ink-400"> · {pct.toFixed(1)}%</span>}
          </span>
          {running && live && (
            <>
              <span className="text-volt-300 font-medium">{speed(live.speedBps)}</span>
              <span>ETA {eta(live.etaSecs)}</span>
              {d.kind === "http" && (
                <span className="inline-flex items-center gap-1" title="active / target connections">
                  <Zap size={12} className="text-iris-400" /> {live.activeConnections}/{live.targetConnections}
                </span>
              )}
              {live.fragmentsTotal != null && (
                <span>
                  frag {live.fragmentsDone ?? 0}/{live.fragmentsTotal}
                </span>
              )}
              {live.retries > 0 && <span className="text-warn-500">{live.retries} retries</span>}
            </>
          )}
          {d.state === "completed" && d.avgBps != null && <span>avg {speed(d.avgBps)}</span>}
          {!compact && <span className="truncate max-w-[340px] text-ink-400">{displayUrl(d.url)}</span>}
          {d.error && d.state !== "completed" && (
            <span className="text-bad-500 truncate max-w-[420px]" title={d.error}>
              {d.error}
            </span>
          )}
        </div>
      </div>

      <div className="col-start-2 md:col-start-3 justify-self-end flex items-center gap-2 md:gap-0.5 opacity-80 group-hover:opacity-100">
        {running && (
          <IconButton label="Pause" onClick={act(() => api.pause(d.id), "pause")}>
            <Pause size={16} />
          </IconButton>
        )}
        {d.state === "paused" && (
          <IconButton label="Resume" onClick={act(() => api.resume(d.id), "resume")}>
            <Play size={16} />
          </IconButton>
        )}
        {d.state === "queued" && (
          <IconButton label="Hold in queue" onClick={act(() => api.pause(d.id), "pause")}>
            <Pause size={16} />
          </IconButton>
        )}
        {d.state === "failed" && (
          <IconButton label="Retry" onClick={act(() => api.retry(d.id), "retry")}>
            <RotateCcw size={16} />
          </IconButton>
        )}
        {!["completed", "cancelled", "failed"].includes(d.state) && (
          <IconButton label="Cancel" onClick={act(() => api.cancel(d.id), "cancel")}>
            <Square size={15} />
          </IconButton>
        )}
        {isAndroid && d.state === "completed" && (
          <IconButton label="Open" onClick={act(() => api.openPath(d.id, false), "open the file")}>
            <ExternalLink size={16} />
          </IconButton>
        )}
        <IconButton label={d.state === "completed" ? "Show in folder" : "Open folder"} onClick={act(() => api.openPath(d.id, true), "open folder")}>
          <FolderOpen size={16} />
        </IconButton>
        <IconButton label="Remove" onClick={() => (d.state === "completed" ? setConfirm(true) : void act(() => api.remove(d.id), "remove")())}>
          <Trash2 size={16} />
        </IconButton>
      </div>

      <Modal
        open={confirm}
        onOpenChange={setConfirm}
        title="Remove download"
        footer={
          <>
            <Button variant="secondary" onClick={() => { setConfirm(false); void act(() => api.remove(d.id, false), "remove")(); }}>
              Remove from list
            </Button>
            <Button variant="danger" onClick={() => { setConfirm(false); void act(() => api.remove(d.id, true), "delete")(); }}>
              Delete file too
            </Button>
          </>
        }
      >
        <p>
          Remove <span className="font-medium text-ink-100">{name}</span> from VELOCITY? Deleting the file cannot be undone.
        </p>
      </Modal>
    </div>
  );
});
