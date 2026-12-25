import { AddUrlBar } from "@/components/AddUrlBar";
import { Chart } from "@/components/Chart";
import { DownloadRow } from "@/components/DownloadRow";
import { PageHeader } from "@/components/PageHeader";
import { Button, Empty, Figure, SectionTitle } from "@/components/ui/primitives";
import { isAndroid } from "@/lib/ipc";
import { bytes, mbit, speed } from "@/lib/format";
import { useDownloads } from "@/stores/downloads";
import { useUi } from "@/stores/ui";

export function Dashboard() {
  const stats = useDownloads((s) => s.stats);
  const history = useDownloads((s) => s.speedHistory);
  const all = useDownloads((s) => s.byId);
  const loaded = useDownloads((s) => s.loaded);
  const go = useUi((s) => s.go);
  const recent = Object.values(all)
    .sort((a, b) => b.updatedAtMs - a.updatedAtMs)
    .slice(0, 6);
  const peak = history.reduce((m, s) => Math.max(m, s.speedBps), 0);
  const moving = (stats?.activeDownloads ?? 0) > 0;
  const [value, unit] = speed(stats?.totalSpeedBps).split(" ");

  return (
    <>
      <PageHeader title="Dashboard" />
      <AddUrlBar autoFocus={!isAndroid} />

      <section aria-label="Speed" className="mb-8">
        <div className="flex flex-wrap items-end justify-between gap-x-10 gap-y-5">
          <div>
            <p className={`num text-[56px] font-bold leading-none tracking-tight [font-stretch:125%] md:text-[76px] ${moving ? "" : "text-quiet"}`}>
              {value}
              <span className="ml-2 text-xl font-semibold tracking-normal">{unit}</span>
            </p>
            <p className="num mt-2 text-muted">
              {moving ? `${mbit(stats?.totalSpeedBps)} Mbit/s, peak ${mbit(peak)}` : "Nothing is downloading"}
            </p>
          </div>
          <dl className="flex w-full justify-between gap-x-4 lg:w-auto lg:gap-x-10">
            <Figure label="Running" value={stats?.activeDownloads ?? 0} sub={`${stats?.queued ?? 0} waiting`} />
            <Figure label="Connections" value={stats?.activeConnections ?? 0} />
            <Figure label="Finished" value={stats?.completed ?? 0} sub={`${stats?.failed ?? 0} failed`} />
            <Figure label="Saved" value={bytes(stats?.totalDownloadedBytes ?? 0)} />
          </dl>
        </div>
        {/* two minutes of samples; without any movement in them there is nothing to draw */}
        {peak > 0 ? (
          <div className="mt-6">
            <Chart points={history.map((s) => ({ t: s.tMs, v: (s.speedBps * 8) / 1e6 }))} height={150} unit="Mbit/s" name="Download speed" />
          </div>
        ) : (
          <div className="mt-6 border-t border-line" />
        )}
      </section>

      <section>
        <SectionTitle
          action={
            recent.length > 0 && (
              <Button size="sm" variant="ghost" className="-mr-3" onClick={() => go("downloads")}>
                Show all
              </Button>
            )
          }
        >
          Latest downloads
        </SectionTitle>
        {recent.length
          ? recent.map((d) => <DownloadRow key={d.id} d={d} compact />)
          : loaded && <Empty title="Paste your first link above" body={`Files are downloaded over several connections when the server allows it. Video pages let you choose the quality first.${isAndroid ? " You can also share a link to VELOCITY from another app." : ""}`} />}
      </section>
    </>
  );
}
