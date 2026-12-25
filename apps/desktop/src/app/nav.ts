import { Activity, ArrowDownToLine, Clapperboard, History, LayoutDashboard, ListOrdered, ScrollText, Settings2, type LucideIcon } from "lucide-react";
import { useDownloads } from "@/stores/downloads";
import type { Route } from "@/stores/ui";

export interface NavItem {
  id: Route;
  label: string;
  icon: LucideIcon;
}

/** What people come for. */
export const MAIN: NavItem[] = [
  { id: "dashboard", label: "Dashboard", icon: LayoutDashboard },
  { id: "downloads", label: "Downloads", icon: ArrowDownToLine },
  { id: "extractor", label: "Video", icon: Clapperboard },
  { id: "queue", label: "Queue", icon: ListOrdered },
  { id: "history", label: "History", icon: History },
];

/** The app itself. */
export const TOOLS: NavItem[] = [
  { id: "performance", label: "Performance", icon: Activity },
  { id: "settings", label: "Settings", icon: Settings2 },
  { id: "diagnostics", label: "Diagnostics", icon: ScrollText },
];

export const useRunningCount = () => useDownloads((s) => Object.values(s.byId).filter((d) => d.state === "downloading" || d.state === "processing").length);
