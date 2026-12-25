import { memo, useState } from "react";
import { Ellipsis, ExternalLink, File, FileArchive, FileAudio, FileImage, FileVideo, FolderOpen, Pause, Play, RotateCcw, Trash2, X } from "lucide-react";
import { Lanes, ProgressBar, StatusText } from "@/components/Status";
import { Button, IconButton, Modal } from "@/components/ui/primitives";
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
  /** phones show the main action only, the others after a tap */
  const [more, setMore] = useState(false);
  const name = displayName(d);
  const Icon = iconFor(name, d.kind);
  const { done, total, pct } = progressOf(d);
  const running = isRunning(d.state);
  const live = running ? d.live : null;
  const completed = d.state === "completed";
  const unfinished = running || d.state === "paused";

  const act = (f: () => Promise<unknown>, what: string) => () =>
    f().catch((e) => toast({ kind: "error", title: `Could not ${what}`, body: errorText(e) }));

  return (
    <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-2 border-t border-line pb-3 pt-1.5 md:grid-cols-[52px_minmax(0,1fr)_36px_82px] md:gap-x-4 md:py-3.5" data-testid="download-row" data-state={d.state}>
      <div className="row-span-2 hidden h-9 w-13 place-items-center self-start overflow-hidden rounded-md bg-surface text-muted md:grid">
        {d.thumbnail ? <img src={d.thumbnail} alt="" className="h-full w-full object-cover" referrerPolicy="no-referrer" /> : <Icon size={20} aria-hidden />}
      </div>

      <div className="flex min-w-0 items-baseline gap-4">
        <p className="selectable min-w-0 flex-1 truncate text-left text-base font-medium" title={name} dir="auto">
          {name}
        </p>
        {(total != null || done > 0) && <p className="num wide shrink-0 text-base font-semibold">{unfinished && pct != null ? `${pct.toFixed(pct < 10 ? 1 : 0)}%` : bytes(total ?? done)}</p>}
      </div>

      <div className="order-last col-span-full min-w-0 md:order-none md:col-span-1 md:col-start-2 md:row-start-2">
        {unfinished && (
          <div className="md:mt-2">
            <ProgressBar pct={pct ?? (running ? null : 0)} moving={running} label={`Progress of ${name}`} />
          </div>
        )}
        <div className="num flex flex-wrap items-center gap-x-3 gap-y-1 pt-1.5 md:gap-x-4 text-xs text-muted">
          <StatusText state={d.state} iconOnPhone={live != null} />
          {unfinished && (
            <span>
              {bytes(done)}
              {total != null && <> of {bytes(total)}</>}
            </span>
          )}
          {live && (
            <>
              {live.etaSecs != null && <span>{eta(live.etaSecs)} left</span>}
              {d.kind === "http" && <Lanes active={live.activeConnections} target={live.targetConnections} />}
              {live.fragmentsTotal != null && (
                <span>
                  part {live.fragmentsDone ?? 0} of {live.fragmentsTotal}
                </span>
              )}
              {live.retries > 0 && <span className="text-warn">{live.retries === 1 ? "1 retry" : `${live.retries} retries`}</span>}
              <span className="ml-auto font-semibold text-fg">{speed(live.speedBps)}</span>
            </>
          )}
          {completed && d.avgBps != null && <span>{speed(d.avgBps)} on average</span>}
          {d.error && !completed && (
            <span className="min-w-0 max-w-full break-words text-bad" title={d.error}>
              {d.error}
            </span>
          )}
          {!compact && !running && <span className="hidden min-w-0 truncate text-quiet md:block md:max-w-[340px]">{displayUrl(d.url)}</span>}
        </div>
      </div>

      <div className="-mr-2 flex items-center md:col-start-3 md:row-span-2 md:row-start-1 md:mr-0 md:self-start">
        {(running || d.state === "queued") && (
          <IconButton label={running ? "Pause" : "Hold in queue"} onClick={act(() => api.pause(d.id), "pause")}>
            <Pause size={18} />
          </IconButton>
        )}
        {d.state === "paused" && (
          <IconButton label="Resume" onClick={act(() => api.resume(d.id), "resume")}>
            <Play size={18} />
          </IconButton>
        )}
        {d.state === "failed" && (
          <IconButton label="Retry" onClick={act(() => api.retry(d.id), "retry")}>
            <RotateCcw size={18} />
          </IconButton>
        )}
        {isAndroid && completed && (
          <IconButton label="Open" onClick={act(() => api.openPath(d.id, false), "open the file")}>
            <ExternalLink size={18} />
          </IconButton>
        )}
        <IconButton label={more ? "Fewer actions" : "More actions"} aria-expanded={more} className="md:hidden" onClick={() => setMore((m) => !m)}>
          <Ellipsis size={18} />
        </IconButton>
      </div>

      <div className={cn(more ? "flex" : "hidden", "order-last col-span-full -mr-2 justify-end md:order-none md:col-span-1 md:col-start-4 md:row-span-2 md:row-start-1 md:-ml-4 md:-mr-2.5 md:flex md:self-start")}>
        {!["completed", "cancelled", "failed"].includes(d.state) && (
          <IconButton label="Cancel" onClick={act(() => api.cancel(d.id), "cancel")}>
            <X size={18} />
          </IconButton>
        )}
        <IconButton label={completed ? "Show in folder" : "Open folder"} onClick={act(() => api.openPath(d.id, true), "open folder")}>
          <FolderOpen size={18} />
        </IconButton>
        <IconButton label="Remove" onClick={() => (completed ? setConfirm(true) : void act(() => api.remove(d.id), "remove")())}>
          <Trash2 size={18} />
        </IconButton>
      </div>

      <Modal
        open={confirm}
        onOpenChange={setConfirm}
        title="Remove download"
        footer={
          <>
            <Button size="sm" onClick={() => { setConfirm(false); void act(() => api.remove(d.id, false), "remove")(); }}>
              Remove from list
            </Button>
            <Button size="sm" variant="danger" onClick={() => { setConfirm(false); void act(() => api.remove(d.id, true), "delete")(); }}>
              Delete file too
            </Button>
          </>
        }
      >
        <p>
          Remove <bdi className="font-medium text-fg">{name}</bdi> from VELOCITY? Deleting the file cannot be undone.
        </p>
      </Modal>
    </div>
  );
});
