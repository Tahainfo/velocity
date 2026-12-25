import { useMemo, useState } from "react";
import { FolderOpen, Pause, Play } from "lucide-react";
import { AddUrlBar } from "@/components/AddUrlBar";
import { DownloadRow } from "@/components/DownloadRow";
import { PageHeader } from "@/components/PageHeader";
import { Button, Empty } from "@/components/ui/primitives";
import { cn } from "@/lib/format";
import type { DownloadView } from "@/lib/schemas";
import { api } from "@/services/api";
import { isRunning, useDownloads } from "@/stores/downloads";
import { errorText, useUi } from "@/stores/ui";

const FILTERS = {
  all: () => true,
  active: (d) => isRunning(d.state),
  queued: (d) => d.state === "queued",
  paused: (d) => d.state === "paused",
  completed: (d) => d.state === "completed",
  failed: (d) => d.state === "failed" || d.state === "cancelled",
} satisfies Record<string, (d: DownloadView) => boolean>;
type Filter = keyof typeof FILTERS;

export function Downloads() {
  const byId = useDownloads((s) => s.byId);
  const loaded = useDownloads((s) => s.loaded);
  const toast = useUi((s) => s.toast);
  const [filter, setFilter] = useState<Filter>("all");

  const all = useMemo(() => Object.values(byId).sort((a, b) => b.createdAtMs - a.createdAtMs || b.queuePosition - a.queuePosition), [byId]);
  const list = all.filter(FILTERS[filter]);

  const bulk = (f: () => Promise<unknown>) => () => f().catch((e) => toast({ kind: "error", title: "Action failed", body: errorText(e) }));

  return (
    <>
      <PageHeader
        title="Downloads"
        actions={
          <>
            <Button size="sm" onClick={bulk(api.pauseAll)}>
              <Pause size={15} aria-hidden /> Pause all
            </Button>
            <Button size="sm" onClick={bulk(api.resumeAll)}>
              <Play size={15} aria-hidden /> Resume all
            </Button>
            <Button size="sm" variant="ghost" onClick={bulk(api.openFolder)}>
              <FolderOpen size={15} aria-hidden /> Folder
            </Button>
          </>
        }
      />
      <AddUrlBar />
      <div className="no-bar -mx-4 flex gap-1 overflow-x-auto px-4 md:mx-0 md:px-0" role="group" aria-label="Show">
        {(Object.keys(FILTERS) as Filter[]).map((f) => (
          <button
            key={f}
            aria-pressed={filter === f}
            onClick={() => setFilter(f)}
            className={cn(
              "h-11 shrink-0 border-b-2 px-3 capitalize transition-colors first:pl-0 focus-visible:-outline-offset-2",
              filter === f ? "border-brand font-semibold text-fg" : "border-transparent text-muted hover:text-fg",
            )}
          >
            {f} <span className="num ml-0.5 text-xs text-quiet">{all.filter(FILTERS[f]).length}</span>
          </button>
        ))}
      </div>
      {list.length
        ? list.map((d) => <DownloadRow key={d.id} d={d} />)
        : loaded && <Empty title={all.length ? `No ${filter} downloads` : "No downloads yet"} body={all.length ? undefined : "Paste a link above to start."} action={all.length > 0 && <Button size="sm" onClick={() => setFilter("all")}>Show all</Button>} />}
    </>
  );
}
