import { create } from "zustand";

export type Route = "dashboard" | "downloads" | "extractor" | "queue" | "history" | "performance" | "settings" | "diagnostics";

export interface Toast {
  id: number;
  kind: "info" | "success" | "error";
  title: string;
  body?: string;
}

interface UiState {
  route: Route;
  /** URL handed from the quick-add bar to the extractor screen */
  extractorUrl: string;
  /** Counts the requests, so that the same link can be opened again */
  extractorRequest: number;
  /** Android: id of the share that extractorUrl came from */
  extractorShare?: number;
  toasts: Toast[];
  go: (r: Route) => void;
  openExtractor: (url: string, sharedId?: number) => void;
  toast: (t: Omit<Toast, "id">) => void;
  dismiss: (id: number) => void;
}

let next = 1;

/** Each screen is a history entry, so Android's back gesture returns to the last one. */
function remember(from: Route, to: Route) {
  if (from !== to) window.history.pushState({ route: to }, "");
}
window.addEventListener("popstate", (e) => {
  useUi.setState({ route: (e.state as { route?: Route } | null)?.route ?? "dashboard" });
});

export const useUi = create<UiState>((set, get) => ({
  route: "dashboard",
  extractorUrl: "",
  extractorRequest: 0,
  toasts: [],
  go: (route) => {
    remember(get().route, route);
    set({ route });
  },
  openExtractor: (url, sharedId) => {
    remember(get().route, "extractor");
    set((s) => ({ route: "extractor", extractorUrl: url, extractorShare: sharedId, extractorRequest: s.extractorRequest + 1 }));
  },
  toast: (t) => {
    const id = next++;
    set((s) => ({ toasts: [...s.toasts.slice(-3), { ...t, id }] }));
    setTimeout(() => set((s) => ({ toasts: s.toasts.filter((x) => x.id !== id) })), t.kind === "error" ? 7000 : 4000);
  },
  dismiss: (id) => set((s) => ({ toasts: s.toasts.filter((x) => x.id !== id) })),
}));

export function errorText(e: unknown): string {
  if (e && typeof e === "object" && "message" in e && typeof (e as { message: unknown }).message === "string") {
    return (e as { message: string }).message;
  }
  return String(e);
}
