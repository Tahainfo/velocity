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
  toasts: Toast[];
  go: (r: Route) => void;
  openExtractor: (url: string) => void;
  toast: (t: Omit<Toast, "id">) => void;
  dismiss: (id: number) => void;
}

let next = 1;

export const useUi = create<UiState>((set) => ({
  route: "dashboard",
  extractorUrl: "",
  toasts: [],
  go: (route) => set({ route }),
  openExtractor: (url) => set({ route: "extractor", extractorUrl: url }),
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
