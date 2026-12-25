import * as RTooltip from "@radix-ui/react-tooltip";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useRef, type ComponentType } from "react";
import { useBackendEvents, useSharedLinks } from "@/hooks/useBackendEvents";
import { useTheme } from "@/lib/theme";
import { api } from "@/services/api";
import { useUi, type Route } from "@/stores/ui";
import { Dashboard } from "@/features/dashboard/Dashboard";
import { Downloads } from "@/features/downloads/Downloads";
import { Extractor } from "@/features/extractor/Extractor";
import { Queue } from "@/features/queue/Queue";
import { HistoryView } from "@/features/history/History";
import { PerformanceView } from "@/features/analytics/Performance";
import { SettingsView } from "@/features/settings/Settings";
import { Diagnostics } from "@/features/diagnostics/Diagnostics";
import { Sidebar } from "./Sidebar";
import { TabBar } from "./TabBar";
import { Toasts } from "./Toasts";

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

export function App() {
  useBackendEvents();
  useSharedLinks();
  const settings = useQuery({ queryKey: ["settings"], queryFn: api.getSettings });
  useTheme(settings.data?.theme);
  const route = useUi((s) => s.route);
  const main = useRef<HTMLElement>(null);
  useEffect(() => {
    if (main.current) main.current.scrollTop = 0;
  }, [route]);
  const Screen = SCREENS[route];
  return (
    <RTooltip.Provider>
      <div className="flex h-full flex-col md:flex-row">
        <Sidebar />
        <main ref={main} tabIndex={0} className="min-h-0 min-w-0 flex-1 overflow-y-auto focus-visible:-outline-offset-2">
          <div className="mx-auto max-w-[1120px] px-4 py-5 md:px-10 md:py-8">
            <Screen />
          </div>
        </main>
        <TabBar />
        <Toasts />
      </div>
    </RTooltip.Provider>
  );
}
