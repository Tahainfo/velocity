import { z } from "zod";
import { AppErrorSchema } from "./schemas";

/**
 * Typed transport to the Rust core.
 *
 * - Inside the Tauri shell: one command, `velocity`, carries `{ cmd, args }`.
 * - In a plain browser (development / e2e tests): the `velocity-bridge` dev
 *   server exposes the identical contract over localhost HTTP + SSE.
 *
 * Every response is validated with zod before the UI sees it.
 */

export class IpcError extends Error {
  constructor(
    public code: string,
    message: string,
  ) {
    super(message);
  }
}

type Listener = (payload: unknown) => void;

interface Transport {
  invoke(cmd: string, args: Record<string, unknown>): Promise<unknown>;
  listen(event: string, cb: Listener): Promise<() => void>;
  readonly kind: "tauri" | "bridge";
}

const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

function bridgeConfig() {
  const qs = new URLSearchParams(window.location.search);
  const url = qs.get("bridge") ?? import.meta.env.VITE_BRIDGE_URL ?? "http://127.0.0.1:17890";
  const token = qs.get("token") ?? import.meta.env.VITE_BRIDGE_TOKEN ?? "";
  return { url: url.replace(/\/$/, ""), token };
}

function makeTauri(): Transport {
  return {
    kind: "tauri",
    async invoke(cmd, args) {
      const { invoke } = await import("@tauri-apps/api/core");
      return invoke("velocity", { cmd, args });
    },
    async listen(event, cb) {
      const { listen } = await import("@tauri-apps/api/event");
      return listen(event, (e) => cb(e.payload));
    },
  };
}

function makeBridge(): Transport {
  const { url, token } = bridgeConfig();
  const listeners = new Map<string, Set<Listener>>();
  let source: EventSource | null = null;
  const ensure = () => {
    if (source) return;
    source = new EventSource(`${url}/events?token=${encodeURIComponent(token)}`);
  };
  return {
    kind: "bridge",
    async invoke(cmd, args) {
      const r = await fetch(`${url}/invoke/${cmd}`, {
        method: "POST",
        headers: { "content-type": "application/json", "x-velocity-token": token },
        body: JSON.stringify(args),
      });
      const body: unknown = await r.json();
      if (!r.ok) throw body;
      return body;
    },
    async listen(event, cb) {
      ensure();
      let set = listeners.get(event);
      if (!set) {
        set = new Set();
        listeners.set(event, set);
        source!.addEventListener(event, (e) => {
          const data: unknown = JSON.parse((e as MessageEvent<string>).data);
          listeners.get(event)?.forEach((l) => l(data));
        });
      }
      set.add(cb);
      return () => set!.delete(cb);
    },
  };
}

export const transport: Transport = isTauri ? makeTauri() : makeBridge();

export async function call<T>(cmd: string, args: Record<string, unknown>, schema: z.ZodType<T>): Promise<T> {
  let raw: unknown;
  try {
    raw = await transport.invoke(cmd, args);
  } catch (e) {
    const parsed = AppErrorSchema.safeParse(e);
    if (parsed.success) throw new IpcError(parsed.data.code, parsed.data.message);
    if (typeof e === "string") throw new IpcError("error", e);
    throw new IpcError("transport", e instanceof Error ? e.message : "Backend unreachable");
  }
  const res = schema.safeParse(raw);
  if (!res.success) {
    console.error(`invalid response for ${cmd}`, res.error.issues);
    throw new IpcError("invalid_response", `Unexpected response from backend for "${cmd}"`);
  }
  return res.data;
}

export const Void = z.null().or(z.undefined()).transform(() => undefined);

export function onEvent<T>(event: string, schema: z.ZodType<T>, cb: (v: T) => void): Promise<() => void> {
  return transport.listen(event, (payload) => {
    const r = schema.safeParse(payload);
    if (r.success) cb(r.data);
    else console.warn(`dropped invalid ${event} event`, r.error.issues);
  });
}

/** Native folder picker (Tauri only). Returns null in the browser bridge. */
export async function pickFolder(defaultPath?: string): Promise<string | null> {
  if (!isTauri) return null;
  const { open } = await import("@tauri-apps/plugin-dialog");
  const r = await open({ directory: true, multiple: false, defaultPath });
  return typeof r === "string" ? r : null;
}

/** Title bar on the desktop, system bars on a phone. Not needed in a browser. */
export async function setWindowTheme(theme: string, light: boolean): Promise<void> {
  if (!isTauri) return;
  await transport.invoke("window_theme", { theme, light }).catch((e) => console.warn("window theme", e));
}

export const isAndroid = /Android/i.test(navigator.userAgent);
export const canPickFolder = isTauri && !isAndroid;
export const canReceiveShares = isTauri && isAndroid;
