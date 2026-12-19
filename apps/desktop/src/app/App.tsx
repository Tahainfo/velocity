import { Activity, Clapperboard, Gauge, History, LayoutDashboard, ListOrdered, ScrollText, Settings2, ArrowDownToLine, X, CheckCircle2, AlertTriangle, Info } from "lucide-react";
import * as RTooltip from "@radix-ui/react-tooltip";
import { AnimatePresence, motion } from "motion/react";
import type { ComponentType } from "react";
import { useBackendEvents } from "@/hooks/useBackendEvents";
import { cn, mbit, speed } from "@/lib/format";
import { useDownloads } from "@/stores/downloads";
import { useUi, type Route } from "@/stores/ui";
import { Dashboard } from "@/features/dashboard/Dashboard";
import { Downloads } from "@/features/downloads/Downloads";
import { Extractor } from "@/features/extractor/Extractor";
import { Queue } from "@/features/queue/Queue";
import { HistoryView } from "@/features/history/History";
import { PerformanceView } from "@/features/analytics/Performance";
import { SettingsView } from "@/features/settings/Settings";
import { Diagnostics } from "@/features/diagnostics/Diagnostics";

const NAV: Array<{ id: Route; label: string; icon: ComponentType<{ size?: number }> }> = [
  { id: "dashboard", label: "Dashboard", icon: LayoutDashboard },
  { id: "downloads", label: "Downloads", icon: ArrowDownToLine },
  { id: "extractor", label: "Video", icon: Clapperboard },
  { id: "queue", label: "Queue", icon: ListOrdered },
  { id: "history", label: "History", icon: History },
  { id: "performance", label: "Performance", icon: Activity },
  { id: "settings", label: "Settings", icon: Settings2 },
  { id: "diagnostics", label: "Diagnostics", icon: ScrollText },
];

const SCREENS: Record<Route, ComponentType> = {
  dashboard: Dashboard,
  downloads: Downloads,
  extractor: Extractor,
  queue: Queue,
  history: HistoryView,
  performance: PerformanceView,
  settings: SettingsView,
  diagnostics: Diagnostics,
};

function Sidebar() {
  const { route, go } = useUi();
  const stats = useDownloads((s) => s.stats);
  const active = useDownloads((s) => Object.values(s.byId).filter((d) => d.state === "downloading" || d.state === "processing").length);
  return (
    <aside className="w-[232px] shrink-0 h-full flex flex-col border-r border-ink-700 bg-ink-850/80">
      <div className="h-16 flex items-center gap-2.5 px-5">
        <div className="h-8 w-8 rounded-[10px] accent-gradient grid place-items-center shadow-[0_6px_18px_-6px_rgba(139,92,246,0.8)]">
          <Gauge size={17} className="text-white" />
        </div>
        <div className="leading-tight">
          <p className="font-bold tracking-[0.18em] text-[13px]">VELOCITY</p>
          <p className="text-[10px] text-ink-400 tracking-wide">download engine</p>
        </div>
      </div>
      <nav className="px-3 py-2 flex-1 space-y-0.5" aria-label="Main">
        {NAV.map(({ id, label, icon: Icon }) => (
          <button
            key={id}
            onClick={() => go(id)}
            aria-current={route === id ? "page" : undefined}
            className={cn(
              "w-full h-9 flex items-center gap-3 px-3 rounded-[9px] text-[13.5px] transition-colors",
              route === id ? "bg-ink-750 text-ink-100 shadow-[inset_2px_0_0_var(--color-volt-500)]" : "text-ink-300 hover:text-ink-100 hover:bg-ink-800",
            )}
          >
            <Icon size={16} />
            <span className="flex-1 text-left">{label}</span>
            {id === "downloads" && active > 0 && <span className="num text-[11px] px-1.5 rounded bg-volt-500/15 text-volt-300">{active}</span>}
          </button>
        ))}
      </nav>
      <div className="m-3 p-3 rounded-xl bg-ink-800 border border-ink-700">
        <p className="text-[10px] uppercase tracking-[0.12em] text-ink-400">Throughput</p>
        <p className="num text-lg font-semibold mt-0.5" data-testid="sidebar-speed">
          {speed(stats?.totalSpeedBps)}
        </p>
        <p className="num text-[11px] text-ink-400">{mbit(stats?.totalSpeedBps)} Mbit/s · {stats?.activeConnections ?? 0} conns</p>
      </div>
    </aside>
  );
}

function Toasts() {
  const { toasts, dismiss } = useUi();
  const icon = { success: CheckCircle2, error: AlertTriangle, info: Info };
  return (
    <div className="fixed bottom-4 right-4 z-50 flex flex-col gap-2 w-[360px]" aria-live="polite">
      <AnimatePresence>
        {toasts.map((t) => {
          const I = icon[t.kind];
          return (
            <motion.div
              key={t.id}
              initial={{ opacity: 0, y: 12, scale: 0.98 }}
              animate={{ opacity: 1, y: 0, scale: 1 }}
              exit={{ opacity: 0, y: 8 }}
              transition={{ duration: 0.18 }}
              className="panel p-3 pr-2 flex gap-3 shadow-2xl"
              role="status"
            >
              <I size={18} className={cn("mt-0.5 shrink-0", t.kind === "error" ? "text-bad-500" : t.kind === "success" ? "text-ok-500" : "text-volt-400")} />
              <div className="min-w-0 flex-1">
                <p className="text-sm font-medium">{t.title}</p>
                {t.body && <p className="text-xs text-ink-300 mt-0.5 break-words line-clamp-3">{t.body}</p>}
              </div>
              <button onClick={() => dismiss(t.id)} className="text-ink-400 hover:text-ink-100 h-6 w-6 grid place-items-center" aria-label="Dismiss">
                <X size={14} />
              </button>
            </motion.div>
          );
        })}
      </AnimatePresence>
    </div>
  );
}

export function App() {
  useBackendEvents();
  const route = useUi((s) => s.route);
  const Screen = SCREENS[route];
  return (
    <RTooltip.Provider>
      <div className="h-full flex bg-[radial-gradient(1200px_600px_at_80%_-10%,rgba(77,141,255,0.07),transparent_60%),radial-gradient(900px_500px_at_10%_110%,rgba(139,92,246,0.06),transparent_60%)]">
        <Sidebar />
        <main className="flex-1 min-w-0 h-full overflow-y-auto">
          <AnimatePresence mode="wait">
            <motion.div key={route} initial={{ opacity: 0, y: 4 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0 }} transition={{ duration: 0.14 }} className="px-8 py-7 max-w-[1280px] mx-auto">
              <Screen />
            </motion.div>
          </AnimatePresence>
        </main>
        <Toasts />
      </div>
    </RTooltip.Provider>
  );
}

export function PageHeader({ title, sub, actions }: { title: string; sub?: string; actions?: React.ReactNode }) {
  return (
    <div className="flex items-end justify-between gap-4 mb-6">
      <div>
        <h1 className="text-[22px] font-semibold tracking-tight">{title}</h1>
        {sub && <p className="text-sm text-ink-300 mt-1">{sub}</p>}
      </div>
      {actions && <div className="flex items-center gap-2">{actions}</div>}
    </div>
  );
}
