import { useQuery } from "@tanstack/react-query";
import { CheckCircle2, Download, RefreshCw, XCircle } from "lucide-react";
import { PageHeader } from "@/app/App";
import { Button, Panel, SectionTitle } from "@/components/ui/primitives";
import { api } from "@/services/api";
import { errorText, useUi } from "@/stores/ui";

type Tool = { found?: boolean; path?: string; version?: string | null; error?: string };

function Row({ k, v }: { k: string; v: React.ReactNode }) {
  return (
    <div className="flex justify-between gap-6 py-2 border-b border-ink-700/60 last:border-0 text-sm">
      <span className="text-ink-300">{k}</span>
      <span className="text-right text-ink-100 selectable break-all">{v}</span>
    </div>
  );
}

function ToolRow({ name, t }: { name: string; t: Tool | undefined }) {
  const ok = t?.found === true;
  return (
    <div className="flex items-start gap-3 py-2.5 border-b border-ink-700/60 last:border-0">
      {ok ? <CheckCircle2 size={18} className="text-ok-500 mt-0.5" /> : <XCircle size={18} className="text-bad-500 mt-0.5" />}
      <div className="min-w-0 text-sm">
        <p className="font-medium">{name}</p>
        <p className="text-xs text-ink-300 selectable break-all">{ok ? `${t?.version ?? "unknown version"} — ${t?.path}` : t?.error ?? "not found"}</p>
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
        sub="Versions, dependencies and logs"
        actions={
          <>
            <Button size="sm" onClick={() => void Promise.all([d.refetch(), logs.refetch()])}>
              <RefreshCw size={14} /> Refresh
            </Button>
            <Button
              size="sm"
              variant="primary"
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
      <div className="grid md:grid-cols-2 gap-5 mb-5 items-start">
        <Panel className="p-5">
          <SectionTitle>Application</SectionTitle>
          <Row k="App version" v={s("appVersion")} />
          <Row k="Engine version" v={s("engineVersion")} />
          <Row k="Operating system" v={s("os")} />
          <Row k="Architecture" v={s("arch")} />
          <Row k="CPU threads" v={s("cpus")} />
          <Row k="Memory" v={info.totalMemoryMb ? `${s("totalMemoryMb")} MB` : "—"} />
          <Row k="Data folder" v={s("dataDir")} />
          <Row k="Log file" v={s("logPath")} />
          <Row k="Database schema" v={s("dbSchemaVersion")} />
        </Panel>
        <Panel className="p-5">
          <SectionTitle>Dependencies</SectionTitle>
          <ToolRow name="yt-dlp" t={info.ytdlp as Tool | undefined} />
          <ToolRow name="FFmpeg" t={info.ffmpeg as Tool | undefined} />
          <p className="text-xs text-ink-400 mt-3">Downloaded files are never executed by VELOCITY. Executables can only be revealed in their folder.</p>
        </Panel>
      </div>
      <Panel className="p-5">
        <SectionTitle>Recent log</SectionTitle>
        <pre className="selectable text-[11.5px] leading-relaxed font-mono text-ink-200 bg-ink-950 border border-ink-700 rounded-xl p-4 max-h-[360px] overflow-auto whitespace-pre-wrap">
          {logs.data?.lines.length ? logs.data.lines.join("\n") : "No log lines (file logging is enabled in the desktop app)."}
        </pre>
      </Panel>
    </>
  );
}
