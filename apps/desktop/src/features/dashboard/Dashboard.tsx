import { ArrowDownToLine, CheckCircle2, HardDrive, Inbox, Zap } from "lucide-react";
import type { ReactNode } from "react";
import { PageHeader } from "@/app/App";
import { AddUrlBar } from "@/components/AddUrlBar";
import { DownloadRow } from "@/components/DownloadRow";
import { SpeedChart } from "@/components/SpeedChart";
import { Button, Empty, Panel, SectionTitle } from "@/components/ui/primitives";
import { isAndroid } from "@/lib/ipc";
import { bytes, mbit, speed } from "@/lib/format";
import { useDownloads } from "@/stores/downloads";
import { useUi } from "@/stores/ui";

function Stat({ label, value, sub, icon, accent }: { label: string; value: ReactNode; sub?: ReactNode; icon: ReactNode; accent?: boolean }) {
  return (
    <Panel className="p-4">
      <div className="flex items-center justify-between">
        <p className="text-[11px] uppercase tracking-[0.1em] text-ink-400">{label}</p>
        <span className={accent ? "text-volt-400" : "text-ink-400"}>{icon}</span>
      </div>
      <p className="num text-xl md:text-[26px] font-semibold mt-2 leading-none">{value}</p>
      {sub && <p className="num text-xs text-ink-400 mt-1.5">{sub}</p>}
    </Panel>
  );
}

export function Dashboard() {
  const stats = useDownloads((s) => s.stats);
  const history = useDownloads((s) => s.speedHistory);
  const all = useDownloads((s) => s.byId);
  const go = useUi((s) => s.go);
  const recent = Object.values(all)
    .sort((a, b) => b.updatedAtMs - a.updatedAtMs)
    .slice(0, 6);
  const peak = history.reduce((m, s) => Math.max(m, s.speedBps), 0);

  return (
    <>
      <PageHeader title="Dashboard" sub="Live engine overview" />
      <Panel className="p-4 mb-5">
        <AddUrlBar autoFocus={!isAndroid} />
      </Panel>

      <div className="grid grid-cols-2 xl:grid-cols-4 gap-3 md:gap-4 mb-5">
        <Stat label="Download speed" accent icon={<Zap size={16} />} value={speed(stats?.totalSpeedBps)} sub={`${mbit(stats?.totalSpeedBps)} Mbit/s · peak ${mbit(peak)} Mbit/s`} />
        <Stat label="Active" icon={<ArrowDownToLine size={16} />} value={stats?.activeDownloads ?? 0} sub={`${stats?.activeConnections ?? 0} connections · ${stats?.queued ?? 0} queued`} />
        <Stat label="Completed" icon={<CheckCircle2 size={16} />} value={stats?.completed ?? 0} sub={`${stats?.failed ?? 0} failed`} />
        <Stat label="Downloaded" icon={<HardDrive size={16} />} value={bytes(stats?.totalDownloadedBytes ?? 0)} sub="all completed downloads" />
      </div>

      <Panel className="p-5 mb-5">
        <SectionTitle>Network activity</SectionTitle>
        {history.length > 1 ? <SpeedChart data={history} height={200} /> : <div className="h-[200px] grid place-items-center text-sm text-ink-400">Waiting for engine samples…</div>}
      </Panel>

      <Panel>
        <div className="px-5 pt-4">
          <SectionTitle action={<Button size="sm" variant="ghost" onClick={() => go("downloads")}>View all</Button>}>Recent downloads</SectionTitle>
        </div>
        {recent.length ? recent.map((d) => <DownloadRow key={d.id} d={d} compact />) : <Empty icon={<Inbox size={20} />} title="No downloads yet" body="Paste a link above to start. Direct files are split across parallel connections when the server allows it." />}
      </Panel>
    </>
  );
}
