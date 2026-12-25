import { useQuery } from "@tanstack/react-query";
import { Chart } from "@/components/Chart";
import { PageHeader } from "@/components/PageHeader";
import { Lanes } from "@/components/Status";
import { Empty, SectionTitle } from "@/components/ui/primitives";
import { mbit, speed } from "@/lib/format";
import type { Performance } from "@/lib/schemas";
import { api } from "@/services/api";
import { useDownloads } from "@/stores/downloads";

function Gauge({ name, now, note, values, unit, digits }: { name: string; now: string; note: string; values: number[]; unit: string; digits?: number }) {
  return (
    <div>
      <h2 className="text-muted">{name}</h2>
      <p className="num wide text-xl font-semibold">{now}</p>
      <p className="mb-3 text-xs text-quiet">{note}</p>
      {values.length > 1 ? <Chart points={values.map((v) => ({ v }))} height={56} unit={unit} digits={digits} name={name} scale={false} /> : <div className="h-14 border-b border-line-strong" />}
    </div>
  );
}

function Decisions({ d }: { d: Performance["downloads"][number] }) {
  return (
    <div className="border-t border-line py-4" data-testid="perf-download">
      <div className="flex flex-wrap items-center gap-x-6 gap-y-1">
        <h3 className="min-w-0 flex-1 basis-60 truncate text-left text-base font-medium" dir="auto">
          {d.label}
        </h3>
        <div className="num flex items-center gap-4 text-xs text-muted">
          <Lanes active={d.activeConnections} target={d.targetConnections} />
          <span>
            {d.activeConnections} of {d.targetConnections} connections
          </span>
          {d.retries > 0 && <span className="text-warn">{d.retries === 1 ? "1 retry" : `${d.retries} retries`}</span>}
          <span className="font-semibold text-fg">{speed(d.speedBps)}</span>
        </div>
      </div>
      {d.decisions.length > 0 ? (
        <ol className="num mt-3 space-y-1.5 text-xs">
          {d.decisions.map((x, i) => (
            <li key={i} className="flex gap-3 text-muted">
              <span className="w-12 shrink-0 text-quiet">{(x.at_ms / 1000).toFixed(1)} s</span>
              <span className="w-12 shrink-0 font-semibold text-fg">
                {x.from} → {x.to}
              </span>
              <span className="min-w-0 break-words">{x.reason}</span>
            </li>
          ))}
        </ol>
      ) : (
        <p className="mt-2 text-xs text-muted">{d.kind === "media" ? "Video downloads are managed by yt-dlp." : "The number of connections has not changed yet."}</p>
      )}
    </div>
  );
}

export function PerformanceView() {
  const history = useDownloads((s) => s.speedHistory);
  const stats = useDownloads((s) => s.stats);
  const perf = useQuery({ queryKey: ["performance"], queryFn: api.performance, refetchInterval: 1000 });
  const samples = perf.data?.history ?? [];
  const downloads = perf.data?.downloads ?? [];

  return (
    <>
      <PageHeader title="Performance" sub="Measured by the engine while it works." />

      <section className="mb-10">
        <div className="mb-4 flex flex-wrap items-baseline gap-x-4">
          <h2 className="text-base font-semibold">Download speed</h2>
          <p className="num text-muted">
            {mbit(stats?.totalSpeedBps)} Mbit/s now ({speed(stats?.totalSpeedBps)})
          </p>
        </div>
        {history.length > 1 ? <Chart points={history.map((s) => ({ t: s.tMs, v: (s.speedBps * 8) / 1e6 }))} height={220} unit="Mbit/s" name="Download speed" /> : <div className="h-[220px] border-b border-line-strong" />}
        <p className="mt-3 max-w-[70ch] text-xs text-muted">The disk is written at the same rate: every received byte is written once.</p>
      </section>

      <section className="mb-10 grid gap-x-10 gap-y-8 md:grid-cols-3">
        <Gauge name="Connections" now={String(stats?.activeConnections ?? 0)} note={`${stats?.activeDownloads ?? 0} running downloads`} values={samples.map((s) => s.connections)} unit="" />
        <Gauge name="Processor" now={`${(stats?.cpuPercent ?? 0).toFixed(1)}%`} note="of one core" values={samples.map((s) => s.cpuPercent)} unit="%" digits={1} />
        <Gauge name="Memory" now={`${(stats?.memoryMb ?? 0).toFixed(0)} MB`} note="used by VELOCITY" values={samples.map((s) => s.memoryMb)} unit="MB" />
      </section>

      <section>
        <SectionTitle>Why the number of connections changed</SectionTitle>
        {downloads.length === 0 ? <Empty title="Nothing is running" body="Start a download to see how VELOCITY chooses its connections." /> : downloads.map((d) => <Decisions key={d.id} d={d} />)}
      </section>
    </>
  );
}
