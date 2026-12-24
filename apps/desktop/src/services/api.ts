import { z } from "zod";
import { call, Void } from "@/lib/ipc";
import {
  DownloadViewSchema,
  HistoryEntrySchema,
  InspectSchema,
  PerformanceSchema,
  ProbeSchema,
  SettingsSchema,
  StatsSchema,
  type MediaFormat,
  type MediaInfo,
  type PlaylistEntry,
  type QualityPreset,
  type Settings,
} from "@/lib/schemas";

/** One function per backend command; names mirror the Rust dispatch table. */
export const api = {
  appInfo: () =>
    call("app_info", {}, z.object({ name: z.string(), version: z.string(), platform: z.string(), arch: z.string(), dataDir: z.string() })),
  getSettings: () => call("get_settings", {}, SettingsSchema),
  saveSettings: (settings: Settings) => call("save_settings", { settings }, SettingsSchema),
  inspect: (url: string) => call("inspect_url", { url }, InspectSchema),
  addDownload: (url: string, opts: { destDir?: string; filename?: string } = {}) =>
    call("add_download", { url, ...opts }, DownloadViewSchema),
  list: () => call("list_downloads", {}, z.array(DownloadViewSchema)),
  pause: (id: string) => call("pause", { id }, Void),
  resume: (id: string) => call("resume", { id }, Void),
  retry: (id: string) => call("retry", { id }, Void),
  cancel: (id: string) => call("cancel", { id }, Void),
  remove: (id: string, deleteFile = false) => call("remove", { id, deleteFile }, Void),
  pauseAll: () => call("pause_all", {}, Void),
  resumeAll: () => call("resume_all", {}, Void),
  setPriority: (id: string, priority: number) => call("set_priority", { id, priority }, Void),
  reorder: (ids: string[]) => call("reorder", { ids }, Void),
  history: (limit = 500) => call("history", { limit }, z.array(HistoryEntrySchema)),
  removeHistory: (id: number) => call("remove_history", { id }, Void),
  /** `playlist`: list the whole playlist when the link is a video inside one. */
  mediaProbe: (url: string, playlist = false) => call("media_probe", { url, playlist }, ProbeSchema),
  addMediaBatch: (entries: PlaylistEntry[], preset: QualityPreset, folder: string | null) =>
    call(
      "add_media_batch",
      { preset, folder, items: entries.map((e) => ({ url: e.url, title: e.title, thumbnail: e.thumbnail, info: { durationSecs: e.durationSecs, uploader: e.uploader } })) },
      z.object({ added: z.number(), failed: z.array(z.object({ title: z.string().nullable(), message: z.string() })) }),
    ),
  addMedia: (url: string, info: MediaInfo, choice: { preset?: QualityPreset; format?: MediaFormat }) =>
    call(
      "add_media_download",
      {
        url,
        preset: choice.preset ?? null,
        formatId: choice.format?.formatId ?? null,
        formatHasAudio: choice.format?.hasAudio ?? true,
        title: info.title,
        thumbnail: info.thumbnail,
        info: { id: info.id, extractor: info.extractor, durationSecs: info.durationSecs, uploader: info.uploader },
      },
      DownloadViewSchema,
    ),
  stats: () => call("stats", {}, StatsSchema),
  performance: () => call("performance", {}, PerformanceSchema),
  diagnostics: () => call("diagnostics", {}, z.record(z.string(), z.unknown())),
  exportDiagnostics: () => call("export_diagnostics", {}, z.object({ path: z.string() })),
  recentLogs: (lines = 200) => call("recent_logs", { lines }, z.object({ lines: z.array(z.string()) })),
  openPath: (id: string, reveal = false) => call("open_path", { id, reveal }, Void),
  openFolder: () => call("open_folder", {}, Void),
  /** Android: the link another app shared with VELOCITY, until sharedUrlDone. */
  sharedUrl: () => call("shared_url", {}, z.object({ id: z.number(), url: z.string() }).nullable()),
  sharedUrlDone: (id: number) => call("shared_url_done", { id }, Void),
  /** Load yt-dlp now, so that the next link is answered sooner. */
  mediaWarmUp: () => call("media_warm_up", {}, Void),
};
