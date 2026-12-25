import { useMemo, useState } from "react";
import { FolderOpen, RotateCcw, Trash2 } from "lucide-react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { PageHeader } from "@/components/PageHeader";
import { StatusText } from "@/components/Status";
import { Button, Empty, IconButton, Input } from "@/components/ui/primitives";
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
      <PageHeader title="History" actions={<Input type="search" value={term} onChange={(e) => setTerm(e.target.value)} placeholder="Search by name or link" className="w-full md:w-72" aria-label="Filter history" />} />
      {q.isError ? (
        <Empty title="The history could not be read" body={errorText(q.error)} action={<Button size="sm" onClick={() => void q.refetch()}>Try again</Button>} />
      ) : q.data && rows.length === 0 ? (
        term.trim() ? (
          <Empty title={`Nothing matches “${term.trim()}”`} action={<Button size="sm" onClick={() => setTerm("")}>Clear search</Button>} />
        ) : (
          <Empty title="No history yet" body="Finished and failed downloads are listed here." />
        )
      ) : (
        <table className="w-full table-fixed text-left">
          <thead className="text-xs text-muted max-md:sr-only">
            <tr>
              <th scope="col" className="py-2 font-medium">File</th>
              <th scope="col" className="py-2 font-medium md:w-32">Status</th>
              <th scope="col" className="py-2 text-right font-medium md:w-24">Size</th>
              <th scope="col" className="py-2 text-right font-medium md:w-32">Average speed</th>
              <th scope="col" className="py-2 text-right font-medium md:w-24">When</th>
              <th scope="col" className="md:w-24">
                <span className="sr-only">Actions</span>
              </th>
            </tr>
          </thead>
          <tbody>
            {rows.map((h) => {
              const live = h.downloadId ? byId[h.downloadId] : undefined;
              const name = basename(h.finalPath) || displayUrl(h.url);
              return (
                <tr key={h.id} className="num border-t border-line text-muted max-md:grid max-md:grid-cols-[auto_auto_1fr_auto] max-md:items-center max-md:gap-x-4 max-md:py-2.5" data-testid="history-row">
                  <td className="md:py-2.5 md:pr-6 max-md:col-span-3">
                    <p className="truncate text-left text-base font-medium text-fg" title={h.finalPath ?? h.url} dir="auto">
                      {name}
                    </p>
                    {h.error && <p className="truncate text-xs text-bad" title={h.error}>{h.error}</p>}
                  </td>
                  <td className="max-md:row-start-2 max-md:text-xs">
                    <StatusText state={h.state} />
                  </td>
                  <td className="text-right max-md:row-start-2 max-md:text-xs">{h.bytes ? bytes(h.bytes) : "—"}</td>
                  <td className="text-right max-md:hidden">{h.avgBps ? speed(h.avgBps) : "—"}</td>
                  <td className="text-right max-md:row-start-2 max-md:text-left max-md:text-xs">{when(h.finishedAtMs)}</td>
                  <td className="max-md:col-start-4 max-md:row-span-2 max-md:row-start-1">
                    <div className="flex justify-end">
                      {h.state === "completed" && live && (
                        <IconButton label="Show in folder" onClick={() => api.openPath(live.id, true).catch(fail("open"))}>
                          <FolderOpen size={18} />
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
                          <RotateCcw size={18} />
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
                        <Trash2 size={18} />
                      </IconButton>
                    </div>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
    </>
  );
}
