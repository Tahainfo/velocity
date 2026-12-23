# UI ↔ core contract

One command carries everything: Tauri `invoke("velocity", { cmd, args })`, or
`POST /invoke/<cmd>` on the dev bridge (JSON body = `args`). Errors are
`{ code, message }`. All responses are validated by zod in
`apps/desktop/src/lib/schemas.ts`; field names are camelCase.

## Commands

| cmd | args | returns |
|---|---|---|
| `app_info` | – | `{ name, version, platform, arch, dataDir }` |
| `get_settings` | – | `Settings` |
| `save_settings` | `{ settings }` | normalized `Settings` |
| `inspect_url` | `{ url }` | `{ filename, totalBytes, acceptsRanges, resumable, contentType, host, finalUrl(redacted) }` |
| `add_download` | `{ url, destDir?, filename? }` | `DownloadView` (queued) |
| `list_downloads` | – | `DownloadView[]` |
| `pause` / `resume` / `retry` / `cancel` | `{ id }` | `null` |
| `remove` | `{ id, deleteFile? }` | `null` (deleteFile only affects completed files) |
| `pause_all` / `resume_all` | – | `null` |
| `set_priority` | `{ id, priority (-10..10) }` | `null` |
| `reorder` | `{ ids: string[] }` | `null` |
| `history` | `{ limit? }` | `HistoryEntry[]` |
| `remove_history` | `{ id }` | `null` |
| `media_probe` | `{ url, playlist? }` | `{ kind: "video", ...MediaInfo }` or `{ kind: "playlist", title, entries, totalCount, truncated, ... }` (no direct media URLs). `playlist: true` lists the whole playlist when the link is a video inside one |
| `add_media_batch` | `{ items: [{ url, title?, thumbnail?, info? }] (max 500), preset, folder? }` | `{ added, failed: [{ title, message }] }`; `folder` is one folder name inside the download folder |
| `add_media_download` | `{ url, preset? , formatId?, formatHasAudio?, title?, thumbnail?, info? }` | `DownloadView` |
| `stats` | – | `Stats` incl. `history` samples |
| `performance` | – | `Stats` + per-download speed, connections and scheduler decisions |
| `diagnostics` | – | versions, OS, data/log paths, yt-dlp/FFmpeg status, recent redacted errors |
| `export_diagnostics` | – | `{ path }` |
| `recent_logs` | `{ lines? }` | `{ lines }` |
| `open_path` | `{ id, reveal? }` | `null` (executables are always revealed, never opened) |
| `open_folder` | – | `null` |

Error codes: `bad_request`, `blocked`, `invalid_url`, `http`, `network`,
`engine`, `storage`, `io`, `bad_state`, `unknown_command`, `ytdlp_missing`,
`unsupported`, `auth_required`, `drm`, `extractor`.

## Events

| event | payload | rate |
|---|---|---|
| `velocity://progress` | `{ items: LiveProgress[], stats: Stats }` | 4 Hz, one batched message for all downloads |
| `velocity://download-changed` | `DownloadView` | on every state change |
| `velocity://download-removed` | `{ id }` | on removal |
| `velocity://notify` | `{ title, body, kind }` | completion / failure (if enabled); Tauri also shows a native notification |

## Persistence cadence

* Progress → SQLite every 3 s per running download (not per chunk).
* Engine checkpoint → `<file>.velocity.json` every 1 s, after `fsync`.
* State changes → SQLite immediately, in a transaction, validated against the
  state machine; `completed` only through `mark_completed` (file size check).

## `media_probe` error codes

`unsupported` (no video found), `embedded` (no video found, but the page shows
a frame from another website), `auth_required`, `age_restricted`, `bot_check`,
`drm`, `region_locked`, `unavailable`, `not_started`, `refused` (HTTP 403),
`rate_limited`, `network`, `timeout`, `blocked`, `ytdlp_missing`, `extractor`
(anything else, with yt-dlp's own message). `errors.ts` maps them to a title
and advice.
