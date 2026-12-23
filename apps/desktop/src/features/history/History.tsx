import { useMemo, useState } from "react";
import { History as HistoryIcon, RotateCcw, Trash2 } from "lucide-react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { PageHeader } from "@/app/App";
import { Empty, IconButton, Input, Panel, StateBadge } from "@/components/ui/primitives";
import { basename, bytes, displayUrl, speed, when } from "@/lib/format";
import { api } from "@/services/api";
import { useDownloads } from "@/stores/downloads";
import { errorText, useUi } from "@/stores/ui";

export function HistoryView() {
  const qc = useQueryClient();
  const toast = useUi((s) => s.toast);
  const byId = useDownloads((s) => s.byId);
  const q = useQuery({ queryKey: ["history"], queryFn: () => api.history(1000) });
  const [term, setTerm] = useState("");

  const rows = useMemo(() => {
    const t = term.trim().toLowerCase();
    return (q.data ?? []).filter((h) => !t || h.url.toLowerCase().includes(t) || (h.finalPath ?? "").toLowerCase().includes(t));
  }, [q.data, term]);

  const fail = (what: string) => (e: unknown) => toast({ kind: "error", title: `Could not ${what}`, body: errorText(e) });

  return (
    <>
      <PageHeader title="History" sub="Finished and failed transfers" actions={<Input value={term} onChange={(e) => setTerm(e.target.value)} placeholder="Filter…" className="w-64 h-9" aria-label="Filter history" />} />
      <Panel className="overflow-x-auto">
        {q.isLoading ? (
          <p className="p-6 text-sm text-ink-400">Loading…</p>
        ) : rows.length === 0 ? (
          <Empty icon={<HistoryIcon size={20} />} title="No history yet" body="Completed and failed downloads are recorded here." />
        ) : (
          <table className="w-full text-sm num">
            <thead className="text-[11px] uppercase tracking-wider text-ink-400 bg-ink-800">
              <tr>
                <th className="text-left font-medium px-4 md:px-5 py-2.5">File</th>
                <th className="text-left font-medium py-2.5">Status</th>
                <th className="text-right font-medium py-2.5">Size</th>
                <th className="hidden md:table-cell text-right font-medium py-2.5">Avg speed</th>
                <th className="hidden md:table-cell text-right font-medium py-2.5">When</th>
                <th className="py-2.5 pr-4" />
              </tr>
            </thead>
            <tbody>
              {rows.map((h) => {
                const live = h.downloadId ? byId[h.downloadId] : undefined;
                return (
                  <tr key={h.id} className="border-t border-ink-700/60 hover:bg-ink-750/40" data-testid="history-row">
                    <td className="px-4 md:px-5 py-2.5 max-w-[34vw] md:max-w-[420px]">
                      <p className="truncate font-medium">{basename(h.finalPath) || displayUrl(h.url)}</p>
                      <p className="truncate text-xs text-ink-400" title={h.finalPath ?? undefined}>
                        {h.error ?? h.finalPath ?? displayUrl(h.url)}
                      </p>
                    </td>
                    <td className="py-2.5">
                      <StateBadge state={h.state} />
                    </td>
                    <td className="py-2.5 text-right text-ink-200">{bytes(h.bytes)}</td>
                    <td className="hidden md:table-cell py-2.5 text-right text-ink-300">{h.avgBps ? speed(h.avgBps) : "—"}</td>
                    <td className="hidden md:table-cell py-2.5 text-right text-ink-300">{when(h.finishedAtMs)}</td>
                    <td className="py-2.5 pr-1 md:pr-3 text-right md:whitespace-nowrap">
                      {h.state === "completed" && live && (
                        <IconButton label="Show in folder" onClick={() => api.openPath(live.id, true).catch(fail("open"))}>
                          <HistoryIcon size={15} />
                        </IconButton>
                      )}
                      {h.state === "failed" && (
                        <IconButton
                          label="Retry"
                          onClick={() =>
                            (live && live.state === "failed" ? api.retry(live.id) : api.addDownload(h.url).then((d) => useDownloads.getState().addNew(d)))
                              .then(() => toast({ kind: "info", title: "Retrying", body: displayUrl(h.url) }))
                              .catch(fail("retry"))
                          }
                        >
                          <RotateCcw size={15} />
                        </IconButton>
                      )}
                      <IconButton
                        label="Remove entry"
                        onClick={() =>
                          api
                            .removeHistory(h.id)
                            .then(() => qc.invalidateQueries({ queryKey: ["history"] }))
                            .catch(fail("remove entry"))
                        }
                      >
                        <Trash2 size={15} />
                      </IconButton>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        )}
      </Panel>
    </>
  );
}
