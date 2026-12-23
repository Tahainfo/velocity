import { useQuery } from "@tanstack/react-query";
import { Activity, Cpu, MemoryStick, Network, Zap } from "lucide-react";
import { Line, LineChart, ResponsiveContainer, Tooltip, YAxis } from "recharts";
import { PageHeader } from "@/app/App";
import { SpeedChart } from "@/components/SpeedChart";
import { Empty, Panel, SectionTitle } from "@/components/ui/primitives";
import { mbit, speed } from "@/lib/format";
import { api } from "@/services/api";
import { useDownloads } from "@/stores/downloads";

function Mini({ data, k, color, unit }: { data: Array<Record<string, number>>; k: string; color: string; unit: string }) {
  return (
    <div className="h-[70px]">
      <ResponsiveContainer width="100%" height="100%">
        <LineChart data={data} margin={{ top: 6, right: 2, left: 2, bottom: 0 }}>
          <YAxis hide domain={[0, "auto"]} />
          <Tooltip contentStyle={{ background: "#07080b", border: "1px solid #2a3142", borderRadius: 8, fontSize: 12 }} formatter={(v) => [`${Number(v).toFixed(1)} ${unit}`, k]} labelFormatter={() => ""} />
          <Line type="monotone" dataKey={k} stroke={color} strokeWidth={1.75} dot={false} isAnimationActive={false} />
        </LineChart>
      </ResponsiveContainer>
    </div>
  );
}

export function PerformanceView() {
  const history = useDownloads((s) => s.speedHistory);
  const stats = useDownloads((s) => s.stats);
  const perf = useQuery({ queryKey: ["performance"], queryFn: api.performance, refetchInterval: 1000 });
  const sys = (perf.data?.history ?? []).map((s) => ({ cpu: s.cpuPercent, mem: s.memoryMb, conns: s.connections }));

  return (
    <>
      <PageHeader title="Performance" sub="What the engine is doing, measured — not estimated" />
      <div className="grid grid-cols-2 md:grid-cols-4 gap-4 mb-5">
        {[
          { label: "Throughput", icon: <Zap size={15} />, value: `${mbit(stats?.totalSpeedBps)} Mbit/s`, sub: speed(stats?.totalSpeedBps) },
          { label: "Connections", icon: <Network size={15} />, value: stats?.activeConnections ?? 0, sub: `${stats?.activeDownloads ?? 0} downloads` },
          { label: "Process CPU", icon: <Cpu size={15} />, value: `${(stats?.cpuPercent ?? 0).toFixed(1)}%`, sub: "% of one core" },
          { label: "Process memory", icon: <MemoryStick size={15} />, value: `${(stats?.memoryMb ?? 0).toFixed(0)} MB`, sub: "resident set" },
        ].map((c) => (
          <Panel key={c.label} className="p-4">
            <div className="flex justify-between text-ink-400">
              <p className="text-[11px] uppercase tracking-[0.1em]">{c.label}</p>
              {c.icon}
            </div>
            <p className="num text-2xl font-semibold mt-2">{c.value}</p>
            <p className="num text-xs text-ink-400 mt-1">{c.sub}</p>
          </Panel>
        ))}
      </div>

      <Panel className="p-5 mb-5">
        <SectionTitle>Total network throughput (Mbit/s)</SectionTitle>
        {history.length > 1 ? <SpeedChart data={history} height={220} /> : <p className="text-sm text-ink-400 h-[220px] grid place-items-center">Waiting for samples…</p>}
        <p className="text-xs text-ink-400 mt-2">Disk write rate equals this figure: the engine writes every received byte once, with positioned writes and no re-buffering.</p>
      </Panel>

      <div className="grid md:grid-cols-3 gap-4 mb-5">
        <Panel className="p-4">
          <SectionTitle>CPU %</SectionTitle>
          <Mini data={sys} k="cpu" color="#6fa3ff" unit="%" />
        </Panel>
        <Panel className="p-4">
          <SectionTitle>Memory MB</SectionTitle>
          <Mini data={sys} k="mem" color="#a78bfa" unit="MB" />
        </Panel>
        <Panel className="p-4">
          <SectionTitle>Connections</SectionTitle>
          <Mini data={sys} k="conns" color="#34d399" unit="" />
        </Panel>
      </div>

      <Panel className="p-5">
        <SectionTitle>Per-download scheduler</SectionTitle>
        {(perf.data?.downloads ?? []).length === 0 ? (
          <Empty icon={<Activity size={20} />} title="Nothing running" body="Start a download to watch the adaptive controller choose its connection count." />
        ) : (
          <div className="space-y-4">
            {perf.data!.downloads.map((d) => (
              <div key={d.id} className="rounded-xl border border-ink-700 p-4" data-testid="perf-download">
                <div className="flex items-center justify-between gap-4">
                  <p className="font-medium truncate">{d.label}</p>
                  <p className="num text-sm text-ink-300 whitespace-nowrap">
                    <span className="text-volt-300">{speed(d.speedBps)}</span> · {d.activeConnections}/{d.targetConnections} conns · {d.retries} retries
                  </p>
                </div>
                {d.decisions.length > 0 ? (
                  <ol className="mt-3 space-y-1 text-xs num">
                    {d.decisions.map((x, i) => (
                      <li key={i} className="flex gap-3 text-ink-300">
                        <span className="text-ink-500 w-14 shrink-0">{(x.at_ms / 1000).toFixed(1)}s</span>
                        <span className={`w-16 shrink-0 font-semibold ${x.to > x.from ? "text-ok-500" : "text-warn-500"}`}>
                          {x.from} → {x.to}
                        </span>
                        <span className="truncate">{x.reason}</span>
                      </li>
                    ))}
                  </ol>
                ) : (
                  <p className="text-xs text-ink-400 mt-2">{d.kind === "media" ? "Media downloads are driven by yt-dlp." : "No concurrency changes yet."}</p>
                )}
              </div>
            ))}
          </div>
        )}
      </Panel>
    </>
  );
}
