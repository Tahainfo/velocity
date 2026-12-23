import { useMemo, useState } from "react";
import { ArrowDown, ArrowUp, ChevronsDown, ChevronsUp, ListOrdered, Pause, Play } from "lucide-react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { PageHeader } from "@/app/App";
import { Button, Empty, IconButton, Panel, SectionTitle, Select, StateBadge } from "@/components/ui/primitives";
import { bytes, displayUrl } from "@/lib/format";
import { api } from "@/services/api";
import { displayName, sortQueue, useDownloads } from "@/stores/downloads";
import { errorText, useUi } from "@/stores/ui";

export function Queue() {
  const byId = useDownloads((s) => s.byId);
  const toast = useUi((s) => s.toast);
  const qc = useQueryClient();
  const settings = useQuery({ queryKey: ["settings"], queryFn: api.getSettings });
  const [selected, setSelected] = useState<Set<string>>(new Set());

  const queue = useMemo(() => sortQueue(Object.values(byId).filter((d) => ["queued", "paused", "downloading", "inspecting", "processing"].includes(d.state))), [byId]);

  const fail = (e: unknown) => toast({ kind: "error", title: "Queue action failed", body: errorText(e) });

  async function move(index: number, delta: number) {
    const ids = queue.map((d) => d.id);
    const j = Math.max(0, Math.min(ids.length - 1, index + delta));
    const [x] = ids.splice(index, 1);
    ids.splice(j, 0, x!);
    await api.reorder(ids).catch(fail);
  }

  async function setConcurrency(n: number) {
    if (!settings.data) return;
    try {
      const s = await api.saveSettings({ ...settings.data, maxConcurrentDownloads: n });
      qc.setQueryData(["settings"], s);
      toast({ kind: "info", title: `Up to ${n} downloads at once` });
    } catch (e) {
      fail(e);
    }
  }

  const toggle = (id: string) =>
    setSelected((s) => {
      const n = new Set(s);
      if (n.has(id)) n.delete(id);
      else n.add(id);
      return n;
    });

  const batch = async (f: (id: string) => Promise<unknown>) => {
    for (const id of selected) await f(id).catch(fail);
    setSelected(new Set());
  };

  return (
    <>
      <PageHeader
        title="Queue"
        sub="Order and priority decide what starts next"
        actions={
          <div className="flex items-center gap-2 text-sm text-ink-300">
            <label htmlFor="concurrency">Simultaneous downloads</label>
            <Select id="concurrency" disabled={!settings.data} value={settings.data?.maxConcurrentDownloads ?? 3} onChange={(e) => void setConcurrency(Number(e.target.value))} className="h-9 w-20">
              {[1, 2, 3, 4, 5, 6, 8, 10].map((n) => (
                <option key={n} value={n}>
                  {n}
                </option>
              ))}
            </Select>
          </div>
        }
      />
      {selected.size > 0 && (
        <Panel className="p-3 mb-3 flex flex-wrap items-center gap-2">
          <span className="text-sm text-ink-300 px-2">{selected.size} selected</span>
          <Button size="sm" onClick={() => void batch(api.resume)}>
            <Play size={14} /> Start
          </Button>
          <Button size="sm" onClick={() => void batch(api.pause)}>
            <Pause size={14} /> Hold
          </Button>
          <Button size="sm" onClick={() => void batch((id) => api.setPriority(id, 5))}>
            <ChevronsUp size={14} /> High priority
          </Button>
          <Button size="sm" onClick={() => void batch((id) => api.setPriority(id, 0))}>
            Normal
          </Button>
          <Button size="sm" onClick={() => void batch((id) => api.setPriority(id, -5))}>
            <ChevronsDown size={14} /> Low
          </Button>
        </Panel>
      )}
      <Panel>
        <div className="px-5 pt-4">
          <SectionTitle>Pending and running ({queue.length})</SectionTitle>
        </div>
        {queue.length === 0 ? (
          <Empty icon={<ListOrdered size={20} />} title="Queue is empty" body="Queued, paused and running downloads appear here." />
        ) : (
          <ul>
            {queue.map((d, i) => (
              <li key={d.id} className="flex flex-wrap md:flex-nowrap items-center gap-x-3 gap-y-1 px-4 md:px-5 py-2.5 border-t border-ink-700/60" data-testid="queue-row">
                <input type="checkbox" checked={selected.has(d.id)} onChange={() => toggle(d.id)} aria-label={`Select ${displayName(d)}`} className="accent-volt-500 h-4 w-4" />
                <span className="num text-xs text-ink-400 w-6 text-right">{i + 1}</span>
                <div className="min-w-0 flex-1 basis-[70%] md:basis-0">
                  <p className="truncate text-sm font-medium">{displayName(d)}</p>
                  <p className="truncate text-xs text-ink-400">{displayUrl(d.url)}</p>
                </div>
                {d.priority !== 0 && <span className={`text-[11px] font-semibold ${d.priority > 0 ? "text-volt-300" : "text-ink-400"}`}>{d.priority > 0 ? "HIGH" : "LOW"}</span>}
                <span className="num text-xs text-ink-300 ml-auto md:ml-0 md:w-20 text-right">{bytes(d.totalBytes)}</span>
                <StateBadge state={d.state} />
                <IconButton label="Move up" disabled={i === 0} onClick={() => void move(i, -1)}>
                  <ArrowUp size={15} />
                </IconButton>
                <IconButton label="Move down" disabled={i === queue.length - 1} onClick={() => void move(i, 1)}>
                  <ArrowDown size={15} />
                </IconButton>
              </li>
            ))}
          </ul>
        )}
      </Panel>
    </>
  );
}
