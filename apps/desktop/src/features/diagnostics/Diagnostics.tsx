import { useQuery } from "@tanstack/react-query";
import { CheckCircle2, Download, RefreshCw, XCircle } from "lucide-react";
import { PageHeader } from "@/components/PageHeader";
import { Button, SectionTitle } from "@/components/ui/primitives";
import { api } from "@/services/api";
import { errorText, useUi } from "@/stores/ui";

type Tool = { found?: boolean; path?: string; version?: string | null; error?: string };

function Row({ k, v }: { k: string; v: React.ReactNode }) {
  return (
    <div className="flex justify-between gap-6 border-t border-line py-2.5">
      <dt className="shrink-0 text-muted">{k}</dt>
      <dd className="selectable break-all text-right">{v}</dd>
    </div>
  );
}

function ToolRow({ name, t }: { name: string; t: Tool | undefined }) {
  const ok = t?.found === true;
  return (
    <div className="flex items-start gap-3 border-t border-line py-3">
      {ok ? <CheckCircle2 size={18} className="mt-px shrink-0 text-ok" aria-label="Found" /> : <XCircle size={18} className="mt-px shrink-0 text-bad" aria-label="Missing" />}
      <div className="min-w-0">
        <p className="font-medium">{name}</p>
        <p className="selectable break-all text-xs text-muted">{ok ? `${t?.version ?? "Unknown version"}, ${t?.path}` : t?.error ?? "Not found"}</p>
      </div>
    </div>
  );
}

export function Diagnostics() {
  const toast = useUi((s) => s.toast);
  const d = useQuery({ queryKey: ["diagnostics"], queryFn: api.diagnostics });
  const logs = useQuery({ queryKey: ["logs"], queryFn: () => api.recentLogs(300) });
  const info = d.data ?? {};
  const s = (k: string) => (info[k] == null ? "—" : String(info[k]));

  return (
    <>
      <PageHeader
        title="Diagnostics"
        sub="Versions, tools and logs, for when something goes wrong."
        actions={
          <>
            <Button size="sm" onClick={() => void Promise.all([d.refetch(), logs.refetch()])}>
              <RefreshCw size={14} /> Refresh
            </Button>
            <Button
              size="sm"
              
              onClick={() =>
                api
                  .exportDiagnostics()
                  .then((r) => toast({ kind: "success", title: "Diagnostics exported", body: r.path }))
                  .catch((e) => toast({ kind: "error", title: "Export failed", body: errorText(e) }))
              }
            >
              <Download size={14} /> Export
            </Button>
          </>
        }
      />
      <div className="mb-10 grid items-start gap-x-12 gap-y-10 md:grid-cols-2">
        <section>
          <SectionTitle>Application</SectionTitle>
          <dl>
          <Row k="App version" v={s("appVersion")} />
          <Row k="Engine version" v={s("engineVersion")} />
          <Row k="Operating system" v={s("os")} />
          <Row k="Architecture" v={s("arch")} />
          <Row k="CPU threads" v={s("cpus")} />
          <Row k="Memory" v={info.totalMemoryMb ? `${s("totalMemoryMb")} MB` : "—"} />
          <Row k="Data folder" v={s("dataDir")} />
          <Row k="Log file" v={s("logPath")} />
          <Row k="Database schema" v={s("dbSchemaVersion")} />
          </dl>
        </section>
        <section>
          <SectionTitle>Dependencies</SectionTitle>
          <ToolRow name="yt-dlp" t={info.ytdlp as Tool | undefined} />
          <ToolRow name="FFmpeg" t={info.ffmpeg as Tool | undefined} />
          <p className="border-t border-line pt-3 text-xs text-muted">Downloaded files are never executed by VELOCITY. Executables can only be revealed in their folder.</p>
        </section>
      </div>
      <section>
        <SectionTitle>Recent log</SectionTitle>
        <pre tabIndex={0} aria-label="Recent log" className="selectable max-h-[360px] overflow-auto whitespace-pre-wrap break-words rounded-lg bg-surface p-4 font-mono text-xs leading-relaxed text-muted">
          {logs.data?.lines.length ? logs.data.lines.join("\n") : "No log lines (file logging is enabled in the desktop app)."}
        </pre>
      </section>
    </>
  );
}
