import { useEffect } from "react";
import { z } from "zod";
import { canReceiveShares, onEvent } from "@/lib/ipc";
import { addAny, warmUp } from "@/services/addUrl";
import { DownloadViewSchema, ProgressEventSchema } from "@/lib/schemas";
import { api } from "@/services/api";
import { useDownloads } from "@/stores/downloads";
import { errorText, useUi } from "@/stores/ui";
import { useQueryClient } from "@tanstack/react-query";

/**
 * Android: links that other apps share with VELOCITY. The system side keeps a
 * link until it is reported as done, which happens after its video was read (see
 * the Video screen) or its download was added. If the page is loaded again
 * before that, it finds the link again.
 */
export function useSharedLinks() {
  useEffect(() => {
    if (!canReceiveShares) return;
    let seen = 0;
    const take = async () => {
      if (document.visibilityState !== "visible") return;
      void warmUp();
      try {
        const shared = await api.sharedUrl();
        if (!shared || shared.id === seen) return;
        seen = shared.id;
        await addAny(shared.url, shared.id);
      } catch (e) {
        useUi.getState().toast({ kind: "error", title: "Could not add the shared link", body: errorText(e) });
      }
    };
    void take();
    const arrived = onEvent("velocity://shared", z.unknown(), () => void take());
    document.addEventListener("visibilitychange", take);
    window.addEventListener("focus", take);
    return () => {
      void arrived.then((stop) => stop());
      document.removeEventListener("visibilitychange", take);
      window.removeEventListener("focus", take);
    };
  }, []);
}

/** Load the list once, then keep it live from backend events. */
export function useBackendEvents() {
  const qc = useQueryClient();
  useEffect(() => {
    let alive = true;
    const unsubs: Array<() => void> = [];
    const { setAll, upsert, remove, applyProgress } = useDownloads.getState();

    api
      .list()
      .then((l) => alive && setAll(l))
      .catch((e) => useUi.getState().toast({ kind: "error", title: "Cannot reach the VELOCITY engine", body: errorText(e) }));

    const subs = [
      onEvent("velocity://progress", ProgressEventSchema, (p) => applyProgress(p.items, p.stats)),
      onEvent("velocity://download-changed", DownloadViewSchema, (d) => {
        upsert(d);
        if (d.state === "completed" || d.state === "failed") void qc.invalidateQueries({ queryKey: ["history"] });
      }),
      onEvent("velocity://download-removed", z.object({ id: z.string() }), ({ id }) => remove(id)),
      onEvent("velocity://notify", z.object({ title: z.string(), body: z.string(), kind: z.string() }), (n) =>
        useUi.getState().toast({ kind: n.kind === "failed" ? "error" : "success", title: n.title, body: n.body }),
      ),
    ];
    for (const s of subs) void s.then((u) => (alive ? unsubs.push(u) : u()));
    return () => {
      alive = false;
      unsubs.forEach((u) => u());
    };
  }, [qc]);
}
