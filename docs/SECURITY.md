# Security model

## Threat model

VELOCITY processes untrusted input from several directions:

| source | examples of hostile input |
|---|---|
| URLs pasted by the user or sent by a browser extension | `file://`, `http://169.254.169.254/…`, `http://192.168.1.1/admin`, URLs starting with `-` |
| remote servers | redirects to internal hosts, DNS answers pointing at 127.0.0.1, lying `Content-Range`, content changing mid-download, filenames like `../../x` or `CON.txt`, RTL-override extension spoofing |
| extractor metadata | titles/filenames with path separators, playlists pointing at private IPs, DRM-flagged formats |
| local attacker on the machine | other processes reaching a local HTTP control port |

Assets: the user's filesystem, the user's LAN and cloud-metadata endpoints,
credentials/cookies for authorized sites, the integrity of downloaded files.

## Mitigations (implemented and tested)

| # | requirement | implementation | test |
|---|---|---|---|
| 1 | URL schemes | only `http`/`https`; URLs with embedded credentials refused | `velocity-network` `blocks_private_destinations` |
| 2 | SSRF | loopback, RFC1918, link-local (incl. 169.254.169.254), CGNAT, ULA, IPv4-mapped IPv6, 0.0.0.0, multicast, reserved ranges blocked unless the user enables "Allow local network targets" | same + `default_policy_blocks_local_targets` (engine), `queue_download_pause_resume_history` (app) |
| 3 | numeric host tricks | `url` crate WHATWG normalization of `2130706433`, `0x7f.1`, `0177.0.0.1` before checks | `decimal_and_octal_ip_forms_are_normalized` |
| 4 | redirects | every hop re-checked by a custom reqwest redirect policy; max 10 | engine `follows_redirects` |
| 5 | DNS rebinding | custom DNS resolver drops non-public answers at connect time, for every connection | `default_policy_blocks_local_targets` |
| 6 | path traversal / filenames | `sanitize_filename`: no separators, `:`, control chars, RTL overrides, leading dots, trailing dots/spaces, Windows reserved names, 200-byte cap with extension kept; property-tested | `sanitized_is_always_a_single_safe_component`, app test `../../evil.bin` |
| 7 | overwrite protection | never overwrite: unique ` (n)` names, temp file + atomic rename | `existing_file_is_never_overwritten` |
| 8 | integrity | `206`/`Content-Range` validation, ETag per response, coverage check, optional SHA-256, `mark_completed` re-checks size; on a SHA-256 mismatch the part file and checkpoint are deleted so a retry downloads again instead of "completing" from bytes known to be wrong (phase 2 fix) | `content_change_mid_download_is_detected`, `checksum_mismatch_is_reported` (+ `no_leftovers`), `completion_requires_real_file` |
| 9 | command injection | child processes use argv arrays, never a shell; URL passed after `--`; `--ignore-config`; no `--exec`; output path must be inside the chosen folder | `rejects_option_injection_and_local_urls` |
| 9a | playlists | entries must be http(s) pages, direct media URLs stay in the backend, every item is checked by the URL policy when queued, and the folder name is reduced to one path component | `playlist_entries_hide_direct_media_urls`, `playlist_is_listed_queued_in_a_folder_and_pages_are_explained` |
| 10 | HLS fragment URLs | every playlist/fragment URL re-checked by the policy; encrypted (incl. SAMPLE-AES) and live playlists refused | `hls_policy_blocks_local_fragments`, `parse_master_and_media` |
| 11 | DRM | formats flagged `has_drm` are never offered; DRM errors classified and surfaced; no circumvention code exists | `parses_metadata_and_only_offers_real_presets` |
| 12 | executing downloads | VELOCITY never executes downloaded files. "Open" on executable-like extensions (`.exe .msi .bat .cmd .ps1 .lnk .js .vbs .scr …`) only reveals the file in Explorer | `risky_extensions` |
| 13a | request headers on inspection | headers that a source requires (cookies/referer from yt-dlp) are sent on the inspection request too, not only on data requests | `request_headers_are_sent_on_inspection_too` |
| 13 | secrets in logs/UI | URLs are redacted (query, fragment, userinfo removed) in inspection results, diagnostics and exports; request headers supplied for media (cookies/referer) live only in the backend | `redaction`, app test asserts `sig=SECRET` is not returned |
| 14 | Tauri capabilities | only `core:default` and `dialog:allow-open`; no fs/shell/http plugins exposed to the webview; strict CSP (`script-src 'self'`, no remote origins) | config review |
| 15 | dev bridge | binds 127.0.0.1 only, random 128-bit token required on every request (header or query), CORS limited to the Vite origins, not shipped in the desktop bundle | e2e suite uses it |
| 16 | sidecar binaries | release script downloads yt-dlp/FFmpeg from their official release pages and aborts on SHA-256 mismatch | `tools/release-builder/fetch-sidecars.ps1` |

### Note on `freezePrototype`

Tauri's `freezePrototype` hardening was enabled initially and **broke startup**
(found by launching the real shell: `decimal.js-light`, used by Recharts,
assigns `toString` on its own prototype object, which throws once
`Object.prototype` is frozen — the JavaScript "override mistake"). It is
disabled. The mitigations it adds (prototype-pollution defense) are partly
covered by the strict CSP, no remote script origins and zod validation of all
IPC data. Re-enable only together with a chart library that does not assign
inherited built-ins. `public/boot-errors.js` now shows any startup error
instead of a blank window.

## Not implemented yet (tracked)

* **Credential storage.** There is no cookie/credential import yet, so nothing
  sensitive is stored. When added, secrets must go to Windows Credential
  Manager (via the `keyring` crate) and never to SQLite or logs.
* **Authenticode signing** of installers (requires a certificate the project
  does not have). Installers built by CI are unsigned and are reported as such.
* **Sidecar updates** at runtime (yt-dlp self-update) are intentionally not
  enabled; updates ship with releases so binaries remain checksum-verified.

## Reporting

Please report vulnerabilities privately to the maintainers rather than in a
public issue.
