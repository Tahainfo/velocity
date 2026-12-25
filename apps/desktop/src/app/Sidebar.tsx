import { Chart } from "@/components/Chart";
import { Mark } from "@/components/Mark";
import { cn, speed } from "@/lib/format";
import { useDownloads } from "@/stores/downloads";
import { useUi } from "@/stores/ui";
import { MAIN, TOOLS, useRunningCount, type NavItem } from "./nav";

function Item({ id, label, icon: Icon, count }: NavItem & { count?: number }) {
  const { route, go } = useUi();
  const here = route === id;
  return (
    <button
      onClick={() => go(id)}
      aria-current={here ? "page" : undefined}
      className={cn("flex h-10 w-full items-center gap-3 rounded-md px-3 text-left transition-colors", here ? "bg-brand-soft font-semibold text-fg" : "text-muted hover:bg-raised hover:text-fg")}
    >
      <Icon size={17} className={here ? "text-brand" : undefined} aria-hidden />
      <span className="flex-1">{label}</span>
      {!!count && <span className="num text-xs font-semibold text-brand">{count}</span>}
    </button>
  );
}

export function Sidebar() {
  const stats = useDownloads((s) => s.stats);
  const history = useDownloads((s) => s.speedHistory);
  const running = useRunningCount();
  return (
    <aside className="hidden h-full w-[216px] shrink-0 flex-col border-r border-line bg-surface md:flex">
      <p className="flex items-center gap-2.5 px-6 pb-5 pt-6 text-lg font-extrabold leading-none tracking-tight [font-stretch:125%]">
        <Mark className="h-5 shrink-0 text-brand" />
        VELOCITY
      </p>
      <nav className="flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto px-3" aria-label="Main">
        {MAIN.map((n) => (
          <Item key={n.id} {...n} count={n.id === "downloads" ? running : undefined} />
        ))}
        <div className="mx-3 my-3 border-t border-line" />
        {TOOLS.map((n) => (
          <Item key={n.id} {...n} />
        ))}
      </nav>
      <div className="px-6 pb-6 pt-4">
        {history.length > 1 && <Chart points={history.slice(-120).map((s) => ({ v: (s.speedBps * 8) / 1e6 }))} height={36} unit="Mbit/s" name="Speed" scale={false} />}
        <p className="num wide mt-3 text-lg font-semibold leading-none" data-testid="sidebar-speed">
          {speed(stats?.totalSpeedBps)}
        </p>
        <p className="num mt-1.5 text-xs text-muted">
          {stats?.activeConnections ?? 0} {stats?.activeConnections === 1 ? "connection" : "connections"}
        </p>
      </div>
    </aside>
  );
}
