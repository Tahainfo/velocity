import { useMemo, useState } from "react";
import { ArrowDown, ArrowUp, Pause, Play } from "lucide-react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { PageHeader } from "@/components/PageHeader";
import { StatusText } from "@/components/Status";
import { Button, Checkbox, Empty, IconButton, Select } from "@/components/ui/primitives";
import { bytes } from "@/lib/format";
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
        sub="The order decides what starts next. Select downloads to change several at once."
        actions={
          <div className="flex items-center gap-3">
            <label htmlFor="concurrency" className="text-muted">
              Simultaneous downloads
            </label>
            <Select id="concurrency" disabled={!settings.data} value={settings.data?.maxConcurrentDownloads ?? 3} onChange={(e) => void setConcurrency(Number(e.target.value))} className="w-20">
              {[...new Set([1, 2, 3, 4, 5, 6, 8, 10, settings.data?.maxConcurrentDownloads ?? 3])]
                .sort((a, b) => a - b)
                .map((n) => (
                  <option key={n} value={n}>
                    {n}
                  </option>
                ))}
            </Select>
          </div>
        }
      />
      {selected.size > 0 && (
        <div className="sticky top-0 z-10 mb-3 flex flex-wrap items-center gap-2 rounded-lg bg-raised p-2 pl-4" role="group" aria-label="Selected downloads">
          <span className="num mr-auto font-semibold">{selected.size} selected</span>
          <Button size="sm" onClick={() => void batch(api.resume)}>
            <Play size={15} aria-hidden /> Start
          </Button>
          <Button size="sm" onClick={() => void batch(api.pause)}>
            <Pause size={15} aria-hidden /> Hold
          </Button>
          <Button size="sm" onClick={() => void batch((id) => api.setPriority(id, 5))}>
            High priority
          </Button>
          <Button size="sm" onClick={() => void batch((id) => api.setPriority(id, 0))}>
            Normal
          </Button>
          <Button size="sm" onClick={() => void batch((id) => api.setPriority(id, -5))}>
            Low
          </Button>
        </div>
      )}
      {queue.length === 0 ? (
        <Empty title="The queue is empty" body="Waiting, paused and running downloads appear here." />
      ) : (
        <ul>
          {queue.map((d, i) => (
            <li key={d.id} className="flex items-center gap-x-3 border-t border-line py-2 md:gap-x-4" data-testid="queue-row">
              <label className="-my-1 grid size-11 shrink-0 cursor-pointer place-items-center md:size-9">
                <Checkbox checked={selected.has(d.id)} onChange={() => toggle(d.id)} aria-label={`Select ${displayName(d)}`} />
              </label>
              <span className="num wide w-5 shrink-0 text-right font-semibold text-quiet">{i + 1}</span>
              <div className="min-w-0 flex-1">
                <p className="truncate text-left text-base font-medium" title={displayName(d)} dir="auto">
                  {displayName(d)}
                </p>
                <div className="num mt-0.5 flex flex-wrap items-center gap-x-4 text-xs text-muted">
                  <StatusText state={d.state} />
                  {d.totalBytes != null && <span>{bytes(d.totalBytes)}</span>}
                  {d.priority !== 0 && <span className="font-semibold text-fg">{d.priority > 0 ? "High priority" : "Low priority"}</span>}
                </div>
              </div>
              <div className="flex shrink-0">
                <IconButton label="Move up" disabled={i === 0} onClick={() => void move(i, -1)}>
                  <ArrowUp size={18} />
                </IconButton>
                <IconButton label="Move down" disabled={i === queue.length - 1} onClick={() => void move(i, 1)}>
                  <ArrowDown size={18} />
                </IconButton>
              </div>
            </li>
          ))}
        </ul>
      )}
    </>
  );
}
