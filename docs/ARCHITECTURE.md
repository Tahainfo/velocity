# VELOCITY architecture

```
┌──────────────────────────── apps/desktop ─────────────────────────────┐
│ React + TypeScript UI (Vite, Tailwind v4, Zustand, TanStack Query,    │
│ Zod, React Hook Form, Radix)                                           │
│   src/lib/ipc.ts ── one typed transport, zod-validated responses       │
│        │ Tauri: invoke("velocity", {cmd,args}) + events                │
│        │ Dev/e2e: velocity-bridge over 127.0.0.1 HTTP + SSE            │
├────────┼───────────────────────────────────────────────────────────────┤
│ src-tauri (thin shell): window, tray, notifications, logging,          │
│ single-instance, least-privilege capabilities                          │
└────────┼───────────────────────────────────────────────────────────────┘
         ▼
┌─────────────────────────── crates/velocity-app ───────────────────────┐
│ AppCore: command dispatch table, queue scheduler (priority/position,   │
│ max concurrent), 4 Hz progress pump + batched events, low-rate         │
│ persistence, crash recovery, host profiles, diagnostics                │
└──┬──────────────┬───────────────┬────────────────┬────────────────────┘
   ▼              ▼               ▼                ▼
velocity-engine  velocity-storage velocity-extractor velocity-media
(transfer)       (SQLite WAL)     (yt-dlp provider)  (FFmpeg, native HLS)
   │
   ▼
velocity-network (SSRF policy, DNS filter, redirect checks, inspection)
   │
velocity-core (ranges, state machine, errors, retry, filename safety)
```

Supporting crates: `velocity-fixtures` (deterministic range-addressable
content), `tools/benchmark-server` (fault-injecting HTTP server),
`velocity-benchmark` (`velocity-bench` CLI).

## Boundaries

* **The Rust core never depends on Tauri.** `velocity-app` exposes
  `AppCore::dispatch(cmd, json)` and an `EventSink` trait. The Tauri shell is
  ~150 lines; the dev bridge is another implementation of the same contract.
  This is what makes the UI testable end-to-end on any OS against the real
  engine.
* **The frontend never performs downloads, file I/O or network access.** It
  renders backend state and sends commands. The backend is authoritative.
* **`velocity-engine` knows nothing about the database.** It writes its own
  checkpoint next to the partial file; the app layer mirrors state into SQLite.
  On resume the engine reconciles the checkpoint with the actual file.

## Crate list (as built)

| crate | role |
|---|---|
| velocity-core | `ByteRange`, `RangeSet`, `partition`, `DownloadState` machine, `VelocityError` + `ErrorClass`, `RetryPolicy`, filename sanitization, shared model types |
| velocity-network | `NetworkPolicy` (scheme/host/IP rules), DNS resolver that filters private answers, redirect policy, `inspect()` via `GET Range: bytes=0-0` |
| velocity-engine | `Engine`, work-stealing `WorkPool`, `AdaptiveController`, disk `writer` thread, `checkpoint` reconcile, retries |
| velocity-storage | SQLite schema + migrations, validated state transitions, `mark_completed` guard, crash recovery, host profiles, history, settings |
| velocity-extractor | yt-dlp discovery, `-J` metadata parsing, real-preset computation, JSON progress, error classification |
| velocity-media | FFmpeg/FFprobe probe, merge, remux (temp + verify + rename), native HLS VOD downloader |
| velocity-app | application core + `velocity-bridge` dev server |
| velocity-benchmark | `velocity-bench` reproducible benchmark runner |
| velocity-fixtures | deterministic test content |
| tools/benchmark-server | `velocity-bench-server` |

Differences from the original target layout, and why:

* `velocity-transfer` was merged into `velocity-engine` (the transfer loop,
  pool and writer share private state; splitting them added indirection only).
* `velocity-observability` is `tracing` + the `stats`/`performance` commands in
  `velocity-app`; a separate crate had no code of its own.
* `velocity-platform` is not needed yet: the only platform-specific code is
  positioned I/O (`writer.rs`, `cfg(unix)/cfg(windows)`), `CREATE_NO_WINDOW`
  for child processes, and `opener` for revealing files.
* `velocity-app` was added so the product logic is independent of Tauri.
* SQLite is accessed with `rusqlite` (bundled) instead of SQLx: storage is
  local, single-process and synchronous-friendly; SQLx's async pool and
  compile-time query checking would add build weight without a benefit here.
