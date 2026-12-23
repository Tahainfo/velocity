import { useMemo, useState } from "react";
import { FolderOpen, Inbox, Pause, Play } from "lucide-react";
import { PageHeader } from "@/app/App";
import { AddUrlBar } from "@/components/AddUrlBar";
import { DownloadRow } from "@/components/DownloadRow";
import { Button, Empty, Panel } from "@/components/ui/primitives";
import { cn } from "@/lib/format";
import { api } from "@/services/api";
import { isRunning, useDownloads } from "@/stores/downloads";
import { errorText, useUi } from "@/stores/ui";

const FILTERS = ["all", "active", "queued", "paused", "completed", "failed"] as const;
type Filter = (typeof FILTERS)[number];

export function Downloads() {
  const byId = useDownloads((s) => s.byId);
  const loaded = useDownloads((s) => s.loaded);
  const toast = useUi((s) => s.toast);
  const [filter, setFilter] = useState<Filter>("all");

  const list = useMemo(() => {
    const all = Object.values(byId).sort((a, b) => b.createdAtMs - a.createdAtMs || b.queuePosition - a.queuePosition);
    return all.filter((d) => {
      switch (filter) {
        case "all":
          return true;
        case "active":
          return isRunning(d.state);
        case "failed":
          return d.state === "failed" || d.state === "cancelled";
        default:
          return d.state === filter;
      }
    });
  }, [byId, filter]);

  const counts = useMemo(() => {
    const all = Object.values(byId);
    return {
      all: all.length,
      active: all.filter((d) => isRunning(d.state)).length,
      queued: all.filter((d) => d.state === "queued").length,
      paused: all.filter((d) => d.state === "paused").length,
      completed: all.filter((d) => d.state === "completed").length,
      failed: all.filter((d) => d.state === "failed" || d.state === "cancelled").length,
    } satisfies Record<Filter, number>;
  }, [byId]);

  const bulk = (f: () => Promise<unknown>) => () => f().catch((e) => toast({ kind: "error", title: "Action failed", body: errorText(e) }));

  return (
    <>
      <PageHeader
        title="Downloads"
        sub="Every transfer, live"
        actions={
          <>
            <Button size="sm" onClick={bulk(api.pauseAll)}>
              <Pause size={14} /> Pause all
            </Button>
            <Button size="sm" onClick={bulk(api.resumeAll)}>
              <Play size={14} /> Resume all
            </Button>
            <Button size="sm" variant="ghost" onClick={bulk(api.openFolder)}>
              <FolderOpen size={14} /> Folder
            </Button>
          </>
        }
      />
      <Panel className="p-4 mb-4">
        <AddUrlBar />
      </Panel>
      <div className="flex gap-1 mb-3 overflow-x-auto" role="tablist">
        {FILTERS.map((f) => (
          <button
            key={f}
            role="tab"
            aria-selected={filter === f}
            onClick={() => setFilter(f)}
            className={cn("h-9 md:h-8 px-3 shrink-0 rounded-lg text-[13px] capitalize transition-colors", filter === f ? "bg-ink-750 text-ink-100 border border-ink-600" : "text-ink-300 hover:text-ink-100")}
          >
            {f} <span className="num text-ink-400 ml-1">{counts[f]}</span>
          </button>
        ))}
      </div>
      <Panel>
        {list.length ? (
          list.map((d) => <DownloadRow key={d.id} d={d} />)
        ) : (
          <Empty icon={<Inbox size={20} />} title={loaded ? "Nothing here" : "Loading…"} body={loaded ? "Downloads matching this filter will show up here." : undefined} />
        )}
      </Panel>
    </>
  );
}
