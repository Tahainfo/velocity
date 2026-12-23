import { z } from "zod";

/** Runtime validation of everything that crosses the IPC boundary. */

export const DownloadStateSchema = z.enum([
  "queued",
  "inspecting",
  "downloading",
  "paused",
  "processing",
  "verifying",
  "completed",
  "failed",
  "cancelled",
]);
export type DownloadState = z.infer<typeof DownloadStateSchema>;

export const LiveProgressSchema = z.object({
  id: z.string(),
  state: z.string(),
  downloadedBytes: z.number(),
  totalBytes: z.number().nullable(),
  speedBps: z.number(),
  etaSecs: z.number().nullable(),
  activeConnections: z.number(),
  targetConnections: z.number(),
  retries: z.number(),
  phase: z.string().nullable(),
  fragmentsDone: z.number().nullable(),
  fragmentsTotal: z.number().nullable(),
});
export type LiveProgress = z.infer<typeof LiveProgressSchema>;

export const DownloadViewSchema = z.object({
  id: z.string(),
  url: z.string(),
  kind: z.string(),
  state: DownloadStateSchema,
  destDir: z.string(),
  finalPath: z.string().nullable(),
  filename: z.string().nullable(),
  totalBytes: z.number().nullable(),
  downloadedBytes: z.number(),
  formatSelector: z.string().nullable(),
  priority: z.number(),
  queuePosition: z.number(),
  error: z.string().nullable(),
  sha256: z.string().nullable(),
  avgBps: z.number().nullable(),
  createdAtMs: z.number(),
  updatedAtMs: z.number(),
  completedAtMs: z.number().nullable(),
  title: z.string().nullable(),
  thumbnail: z.string().nullable(),
  live: LiveProgressSchema.nullable(),
});
export type DownloadView = z.infer<typeof DownloadViewSchema>;

export const StatsSchema = z.object({
  totalSpeedBps: z.number(),
  activeDownloads: z.number(),
  activeConnections: z.number(),
  queued: z.number(),
  completed: z.number(),
  failed: z.number(),
  totalDownloadedBytes: z.number(),
  cpuPercent: z.number(),
  memoryMb: z.number(),
  uptimeSecs: z.number(),
  history: z
    .array(
      z.object({
        tMs: z.number(),
        speedBps: z.number(),
        active: z.number(),
        connections: z.number(),
        cpuPercent: z.number(),
        memoryMb: z.number(),
      }),
    )
    .optional(),
});
export type Stats = z.infer<typeof StatsSchema>;
export type StatSample = NonNullable<Stats["history"]>[number];

export const ProgressEventSchema = z.object({
  items: z.array(LiveProgressSchema),
  stats: StatsSchema,
});

export const ProfileSchema = z.enum(["balanced", "max_speed", "gentle"]);

export const SettingsSchema = z.object({
  downloadDir: z.string().min(1, "Choose a folder"),
  maxConcurrentDownloads: z.number().int().min(1).max(20),
  maxConnectionsPerDownload: z.number().int().min(1).max(64),
  maxConnectionsPerHost: z.number().int().min(1).max(64),
  maxConnectionsGlobal: z.number().int().min(1).max(256),
  profile: ProfileSchema,
  writeBufferKb: z.number().int().min(16).max(8192),
  retryMaxAttempts: z.number().int().min(0).max(50),
  notifications: z.boolean(),
  verifySha256: z.boolean(),
  allowPrivateNetwork: z.boolean(),
  ytdlpPath: z.string().nullable(),
  ffmpegPath: z.string().nullable(),
  concurrentFragments: z.number().int().min(1).max(16),
  theme: z.string(),
  autoResumeOnStart: z.boolean(),
});
export type Settings = z.infer<typeof SettingsSchema>;

export const InspectSchema = z.object({
  filename: z.string().nullable(),
  totalBytes: z.number().nullable(),
  acceptsRanges: z.boolean(),
  resumable: z.boolean(),
  contentType: z.string().nullable(),
  host: z.string().nullable(),
  finalUrl: z.string(),
});
export type Inspect = z.infer<typeof InspectSchema>;

export const QualityPresetSchema = z.enum(["best", "p2160", "p1440", "p1080", "p720", "p480", "audio_only"]);
export type QualityPreset = z.infer<typeof QualityPresetSchema>;

export const MediaFormatSchema = z.object({
  formatId: z.string(),
  ext: z.string().nullable(),
  width: z.number().nullable(),
  height: z.number().nullable(),
  fps: z.number().nullable(),
  vcodec: z.string().nullable(),
  acodec: z.string().nullable(),
  tbr: z.number().nullable(),
  filesize: z.number().nullable(),
  protocol: z.string().nullable(),
  hasVideo: z.boolean(),
  hasAudio: z.boolean(),
  note: z.string().nullable(),
});
export type MediaFormat = z.infer<typeof MediaFormatSchema>;

export const MediaInfoSchema = z.object({
  id: z.string(),
  title: z.string(),
  webpageUrl: z.string(),
  extractor: z.string(),
  uploader: z.string().nullable(),
  durationSecs: z.number().nullable(),
  thumbnail: z.string().nullable(),
  formats: z.array(MediaFormatSchema),
  subtitles: z.array(z.string()),
  isLive: z.boolean(),
  presets: z.array(QualityPresetSchema),
});
export type MediaInfo = z.infer<typeof MediaInfoSchema>;

export const PlaylistEntrySchema = z.object({
  url: z.string(),
  title: z.string().nullable(),
  durationSecs: z.number().nullable(),
  thumbnail: z.string().nullable(),
  uploader: z.string().nullable(),
  isPlaylist: z.boolean(),
  unavailable: z.boolean(),
});
export type PlaylistEntry = z.infer<typeof PlaylistEntrySchema>;

export const PlaylistInfoSchema = z.object({
  title: z.string(),
  webpageUrl: z.string(),
  extractor: z.string(),
  uploader: z.string().nullable(),
  entries: z.array(PlaylistEntrySchema),
  totalCount: z.number().nullable(),
  truncated: z.boolean(),
});
export type PlaylistInfo = z.infer<typeof PlaylistInfoSchema>;

export const ProbeSchema = z.discriminatedUnion("kind", [
  MediaInfoSchema.extend({ kind: z.literal("video") }),
  PlaylistInfoSchema.extend({ kind: z.literal("playlist") }),
]);

export const HistoryEntrySchema = z.object({
  id: z.number(),
  downloadId: z.string().nullable(),
  url: z.string(),
  finalPath: z.string().nullable(),
  state: z.string(),
  bytes: z.number().nullable(),
  avgBps: z.number().nullable(),
  error: z.string().nullable(),
  finishedAtMs: z.number(),
});
export type HistoryEntry = z.infer<typeof HistoryEntrySchema>;

export const DecisionSchema = z.object({
  at_ms: z.number(),
  from: z.number(),
  to: z.number(),
  throughput_bps: z.number(),
  reason: z.string(),
});

export const PerformanceSchema = StatsSchema.extend({
  downloads: z.array(
    z.object({
      id: z.string(),
      label: z.string(),
      kind: z.string(),
      speedBps: z.number(),
      activeConnections: z.number(),
      targetConnections: z.number(),
      retries: z.number(),
      decisions: z.array(DecisionSchema),
    }),
  ),
});
export type Performance = z.infer<typeof PerformanceSchema>;

export const AppErrorSchema = z.object({ code: z.string(), message: z.string() });
