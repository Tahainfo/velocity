import { create } from "zustand";
import type { DownloadView, LiveProgress, Stats, StatSample } from "@/lib/schemas";

interface DownloadsState {
  byId: Record<string, DownloadView>;
  loaded: boolean;
  stats: Stats | null;
  /** rolling client-side history of total throughput (~1 sample/250ms, 2 min) */
  speedHistory: StatSample[];
  setAll: (list: DownloadView[]) => void;
  upsert: (d: DownloadView) => void;
  /** Insert the answer to an "add" call. Backend events for the same download may
   * already have arrived and are newer, so an existing entry is left alone. */
  addNew: (d: DownloadView) => void;
  remove: (id: string) => void;
  applyProgress: (items: LiveProgress[], stats: Stats) => void;
}

const MAX_POINTS = 480;

export const useDownloads = create<DownloadsState>((set) => ({
  byId: {},
  loaded: false,
  stats: null,
  speedHistory: [],
  setAll: (list) => set({ byId: Object.fromEntries(list.map((d) => [d.id, d])), loaded: true }),
  upsert: (d) =>
    set((s) => {
      const prev = s.byId[d.id];
      // keep the most recent live data if the record arrives without it
      const merged = d.live == null && prev?.live && isRunning(d.state) ? { ...d, live: prev.live } : d;
      return { byId: { ...s.byId, [d.id]: merged } };
    }),
  addNew: (d) => set((s) => (s.byId[d.id] ? s : { byId: { ...s.byId, [d.id]: d } })),
  remove: (id) =>
    set((s) => {
      const next = { ...s.byId };
      delete next[id];
      return { byId: next };
    }),
  applyProgress: (items, stats) =>
    set((s) => {
      const byId = { ...s.byId };
      const live = new Set(items.map((i) => i.id));
      for (const item of items) {
        const d = byId[item.id];
        if (d) byId[item.id] = { ...d, live: item };
      }
      for (const [id, d] of Object.entries(byId)) {
        if (d.live && !live.has(id)) byId[id] = { ...d, live: null };
      }
      const sample: StatSample = {
        tMs: Date.now(),
        speedBps: stats.totalSpeedBps,
        active: stats.activeDownloads,
        connections: stats.activeConnections,
        cpuPercent: stats.cpuPercent,
        memoryMb: stats.memoryMb,
      };
      const speedHistory = [...s.speedHistory, sample].slice(-MAX_POINTS);
      return { byId, stats, speedHistory };
    }),
}));

export function isRunning(state: string): boolean {
  return state === "downloading" || state === "inspecting" || state === "processing" || state === "verifying";
}

export function sortQueue(list: DownloadView[]): DownloadView[] {
  return [...list].sort(
    (a, b) => b.priority - a.priority || a.queuePosition - b.queuePosition || a.createdAtMs - b.createdAtMs,
  );
}

export function displayName(d: DownloadView): string {
  if (d.title) return d.title;
  if (d.finalPath) return d.finalPath.split(/[\\/]/).pop() ?? d.finalPath;
  if (d.filename) return d.filename;
  try {
    const u = new URL(d.url);
    const last = u.pathname.split("/").filter(Boolean).pop();
    return last ? decodeURIComponent(last) : u.host;
  } catch {
    return d.url;
  }
}

export function progressOf(d: DownloadView): { done: number; total: number | null; pct: number | null } {
  const done = d.live?.downloadedBytes ?? d.downloadedBytes;
  const total = d.live?.totalBytes ?? d.totalBytes;
  if (d.state === "completed") return { done: total ?? done, total: total ?? done, pct: 100 };
  const pct = total && total > 0 ? Math.min(100, (done / total) * 100) : null;
  return { done, total, pct };
}
