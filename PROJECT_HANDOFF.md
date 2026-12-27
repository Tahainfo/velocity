# VELOCITY: project handoff

Written on 26 December 2026 from the files, the Git history, GitHub's records and
fresh test runs, not from earlier summaries. Each status says how it is known:

- **Verified today**: run or read during this audit.
- **Verified by CI**: a GitHub run on the commit named, read today.
- **Documented**: from a report in this repository, not repeated today.
- **Not tested**: nobody has checked it. Do not describe it as working.

Permanent working rules are in [CLAUDE.md](CLAUDE.md).

## 1. Overview and objectives

VELOCITY is a download manager by Taha Ismaili (GitHub `Tahainfo`), MIT
licensed, for Windows first and Android second. Goals, in order:

1. Never lose or corrupt data: verified files, crash-safe resume, no overwriting.
2. Be as fast as the line and the server allow, without hammering servers.
3. Download video from pages through yt-dlp and FFmpeg, and explain failures.
4. Stay honest: real measurements only, no invented support or results.

Repository: <https://github.com/Tahainfo/velocity> (public, default branch `main`).

## 2. Technology and architecture

| Layer | Technology | Where |
|---|---|---|
| Interface | React 19, TypeScript, Vite, Tailwind v4, Zustand, TanStack Query, Zod, Radix | `apps/desktop/src` |
| Shell | Tauri 2 (Windows, Android; Linux for development) | `apps/desktop/src-tauri` (its own Cargo project) |
| Android shell | Kotlin activity, service and plugin, JNI | `apps/desktop/src-tauri/gen/android` |
| Core | Rust workspace: queue, engine, network policy, storage, extractor, media | `crates/` |
| Data | SQLite in WAL mode (`rusqlite`, bundled) | `crates/velocity-storage` |
| Outside programs | yt-dlp, FFmpeg/FFprobe; Python and QuickJS on Android | bundled at build time |
| Lab | fault-injecting server, benchmark runner, command line client | `tools/benchmark-server`, `crates/velocity-benchmark` |

The interface sends one command, `velocity {cmd, args}`, and receives batched
events. `AppCore::dispatch` in `velocity-app` answers; it does not know Tauri. A
development bridge (`velocity-bridge`) serves the same contract over localhost,
so the real interface is tested in a browser against the real engine. Details:
[ARCHITECTURE](docs/ARCHITECTURE.md), [ENGINE_DESIGN](docs/ENGINE_DESIGN.md),
[API_CONTRACTS](docs/API_CONTRACTS.md).

## 3. Decisions that hold

| Decision | Reason |
|---|---|
| Core independent of Tauri | Testable on any system; Android reuses it unchanged |
| One writer thread; a checkpoint only claims bytes already flushed with `fsync` | Resume never trusts data that may be lost |
| Checkpoint every 250 ms | 1.24x to 1.06x bytes re-sent on resume, no measured cost |
| Adaptive mode starts at 2 connections and climbs only on a 10 % gain | Does not load servers that gain nothing |
| Rates use received bytes, windows of at least 1 MiB | A slow line read as 0 Mbit/s before (found on Windows) |
| Inspection asks for `bytes=0-` and its body feeds the first worker | One round trip less |
| Starting queued work holds a lock (`starting` in `AppCore`) | A resume and the tick once started a download twice |
| yt-dlp gets an argument list, never a shell; links on stdin or after `--` | No command or option injection |
| Video links are checked first without a JavaScript engine, then on the full route | Faster on Android; the Windows build has no engine |
| Android keeps a shared link until its video has been read | The page can load twice at start |
| "Open lanes" design: one blue for movement, main action and place; no gradients, glows or card grids | Chosen on 25 December 2026; tokens in `src/styles/index.css` |
| Android builds its own Python 3.14 with OpenSSL 4.1 | Some sites refuse the connections of older ones (section 7, item 1). Branch only |
| Logo: five lanes forming a V, drawn by `tools/brand/make-icons.py` | Never edit icon files by hand |
| No ads. YouTube stays supported. The APK is published on GitHub | Owner's decisions, 24 December 2026 |
| Sites that mainly offer unlicensed content get no dedicated support | See section 12 |

## 4. Features and their status

| Feature | Status |
|---|---|
| Parallel download with work stealing, fixed and adaptive | Verified today (tests, lab) |
| Pause, resume, crash recovery, changed file detection, optional SHA-256 | Verified today (tests); documented on a real Windows PC |
| Private address, redirect and DNS blocking; safe file names | Verified today (tests) |
| Queue, priorities, order, simultaneous limit, history, settings | Verified today (tests, end to end) |
| Video formats, playlists (up to 500), audio only, merging | Verified today with local pages; documented with real YouTube on Windows (0.2.0) |
| Clear reasons when a page cannot be read | Verified today |
| Interface of 0.4.0, dark and light, phone layout | Verified today in Chrome; by CI on Android emulators |
| Windows installer: installs and starts | Verified by CI on a clean Windows runner |
| Windows theme on the title bar | Compiles; **not looked at** |
| Android: background downloads, sharing, media library, updates with the permanent key | Verified by CI on Android 14 and 16 emulators, x86_64 |
| Android on real phones | Owner uses it; section 7 lists what they found |
| Native HLS downloader (`velocity-media/src/hls.rs`) | Tested, but **the app never calls it**; HLS goes through yt-dlp |
| Subtitles | Option in the command line client; **never validated** |

## 5. Git state

- Branch `main`, equal to `origin/main`.
- **Last verified code: `b0513d43349bb9a62538b1c377dd82c7a53e82b6`** ("Builds wait
  and retry when a download server is busy"). The commits that add this handoff
  change documents and one benchmark result only.
- Published version **0.4.0**, tag `v0.4.0` = `269f548`, marked pre-release, 7
  files (setup.exe, MSI, three APKs, two checksum lists). Earlier tags: 0.1.0,
  0.2.0, 0.2.1, 0.3.0.
- `b0513d4` is one commit after the tag and changes only build scripts.
- Remote branches: `main`; `android-impersonation` (section "First task", not merged); `android` (at 0.4.0, part of `main`); `stress` and
  `diag/windows-paths` (old experiments, kept; the owner may delete them).
- The workspace of the previous session holds two stashes from 19 and 20 December.
  They are earlier drafts of work that is committed. They are not on GitHub.

## 6. Test results

### Passed

| Check | Result | Known from |
|---|---|---|
| `cargo fmt --check`, `clippy -D warnings` | clean | today, Linux |
| `cargo test --workspace` | 95 passed, 0 failed, 0 ignored | today, Linux |
| `pnpm typecheck`, `pnpm build` | clean; script 563 KB (177 KB compressed) | today |
| Playwright, real interface and engine | 12 of 12 | today, Chrome on Linux |
| Tauri shell `cargo check` | clean | today, Linux |
| CI on `b0513d4` | Rust on Windows and Linux, frontend, end to end, Windows shell: all passed | CI run 51711229541 |
| Installer built, installed, started | passed on `b0513d4` and on the tag | CI runs 51711227476, 51705426883 |
| Android, 4 emulator runs | all required checks passed on `b0513d4` and on the tag | CI runs 51711229519, 51705426936 |
| `validate.ps1` on the owner's Windows 10 PC | 30 of 34 steps at `f50d5a3` (26 December): 0.4.0 with the branch. 2 Vimeo steps, the network, and an error in the script; the app step passed when repeated on 27 December | [report](docs/WINDOWS_VALIDATION.md) |

### Failed

- Vimeo sample: 2 steps in every Windows run. The site asks for a sign-in; correct answer.
- Internet benchmark on the Windows PC: never completed. The test server was
  unreachable or too slow for VELOCITY, curl and aria2 alike.
- A video page on the owner's phone: HTTP 403 (section 7, item 1).

### Not tested

- The published 0.4.0 installer itself with `validate.ps1`; the run of 26 December
  built its own from the branch. The app's log shows that the owner uses 0.4.0.
- On the owner's PC, by eye: the light theme with its title bar, the new icon and the
  history. The engine fix `b008eee` on that PC.
- Windows 11, ARM Windows, a second Windows PC.
- Android 7 to 13 and 15, and ARM processors in the automated tests.
- YouTube in CI: it refuses the test machines.
- IDM, XDM, Motrix, Edge. No numbers exist for them.
- The cost of `fsync` on NTFS.

### Checked again in the next session, 26 December, on `1c9eb5d`

- Run there, Linux: format and clippy clean, 95 of 95 Rust tests, typecheck and
  build clean, 12 of 12 interface tests in Chrome.
- Reported by the owner, not read there: CI passed; Android passed on the second
  attempt, the first failed because the emulator image download was cut off.

### Branch `android-impersonation`, code `21d8e4f`, 26 December

| Check | Result | Known from |
|---|---|---|
| Format, clippy, Rust tests | clean, 98 passed | Linux, on `7ddabb3`; same Rust code |
| Typecheck, build, Playwright | clean, 13 of 13 | Linux, on `7ddabb3`; same interface |
| CI, Windows and Linux | passed | run 52013234729 |
| Windows installer built, installed, started | passed on `a1a3c27`; later commits change only the Android test | run 52007719543 |
| Android, 4 emulator runs | all required checks passed, first attempt | run 52013234736 |
| Update from the published 0.4.0 with the permanent key | old download kept, new one added | same run |

- APK for 64-bit ARM: 61.8 MB in 0.4.0, now 65.1 MB. For 32-bit ARM: 54.8, now 57.2 MB.
- Time to unpack the tools on the emulators: 6.8 to 12.8 s in 0.4.0 (4 runs), 5.9 to
  9.6 s now (4 runs), but up to 14.3 s in earlier runs with the same Python. They vary
  too much to show a difference. Not measured on a phone.
- YouTube refused the test machines again, before and after.
- An earlier run failed once because the emulator went offline during `adb root`; the
  test now reconnects.

### Engine fix `b008eee`, found by an emulator run on 27 December

- One run of four (52026977471, Android 16) lost a finished 60 MB download: "i/o error:
  File exists (os error 17)". All bytes were on disk; the last save of the progress
  file (`.velocity.json`) was refused, and that alone failed the download. The refusal
  fits Android's media service, which rejects a new file whose name its database still
  lists; the log does not name the refused file, so this part is the likely reading.
  Published versions, 0.4.0 included, have the same code, on Windows too.
- Fix: a second temporary name when the first is refused; and a complete download no
  longer depends on that file. Two tests failed before and pass now.
- Rust tests on Linux: 100 passed; clippy clean. Benchmark, old and new alternating, 30 runs
  each, no failed run. Median seconds before / after: 429 above 4 connections, adaptive
  5.48 / 5.48, fixed 8 4.69 / 4.71; 12 Mbit/s per connection, adaptive 3.04 / 3.04,
  fixed 8 2.29 / 2.29.
- On `b008eee`: CI on Windows and Linux (run 52031732018), the Windows installer with
  the app step (run 52031752984) and all four emulator runs, first attempt (run
  52031731997) passed. The refusal is rare, so passing runs alone do not prove the fix;
  the two tests do. Not yet on the owner's phone or PC.

### Benchmark repeated today

Linux, 2 processors, version 0.4.0, 25 MiB, 6 runs per tool, every file checked.
Raw data: `benchmarks/results/run-1798309686`. Median seconds:

| Server | Adaptive | Fixed 8 | aria2, 16 |
|---|--:|--:|--:|
| Refuses more than 4 connections (429) | 5.80 | **4.73** | 4.91 |
| 12 Mbit/s per connection | 3.03 | 2.29 | **2.16** |

Same picture as on 20 December: no change for better or worse since then.

## 7. Known bugs and limits

1. **Android: some sites answer 403 while the Windows app works.** Reported by the
   owner on 0.4.0, 26 December.
   - Verified: yt-dlp's reader for that site asks for *impersonation*, sending the
     request with the network signature of a real browser. That needs `curl_cffi`.
     The official `yt-dlp.exe` contains it (0.17.0). The Android app does not: its
     Python has only `Cryptodome` and `mutagen`.
   - Verified: yt-dlp warns when impersonation is missing, but VELOCITY 0.4.0 starts
     it with `--no-warnings`, so nobody sees it. The branch removed that option.
   - **Shown on the owner's PC** (Windows 10, 26 December, same network, Python
     3.12.10, yt-dlp 2026.12.12, 3 rounds in changing order): without `curl_cffi`
     the site refused 3 of 3 requests; with it, the only difference, 3 of 3 worked
     with 8 formats; the `yt-dlp.exe` of the installed app also 3 of 3.
   - That refusal was HTTP **410**, the phone showed **403**. Owner's check on the
     phone, same Wi-Fi as the PC: the browser plays the video, the app gets 403.
     So the network is not blocked.
   - **Tested on the owner's phone** (Android 12, arm64, Termux, Python 3.14.11,
     yt-dlp 2026.12.12, 26 December): the link worked 3 of 3 times with `curl_cffi`
     and **also 3 of 3 times without it**. So the missing `curl_cffi` alone does not
     explain the 403 in the app, and the earlier explanation was incomplete.
   - **Cause proven on the same phone**, 26 December: the Python that the app
     carries (3.12.11, OpenSSL 3.5.2), run in Termux with the app's arguments, got
     403 in 3 of 3 rounds; Termux's Python (3.14.11, OpenSSL 4.1.1) worked in 3 of
     3, in changing order, same yt-dlp release, no `curl_cffi` in either.
   - The two send the same ciphers and encodings, but a different TLS greeting:
     order of extensions, groups and signatures. That is very likely what the site
     judges; the test changed the whole Python, so it does not separate the parts.
   - **Fix on the branch `android-impersonation`**: `tools/android/build-python.py`
     builds Python 3.14.11 with OpenSSL 4.1.1 from Termux's recipes, all pinned.
     **Confirmed by the owner on their phone** (Android 12, arm64), 26 December: the test
     APK "works well". The site may refuse this version too one day.
   - If yt-dlp could not appear as a browser and the site answers 403 or 410, the
     error code is now `browser_only`; the phone then names the Windows version.
   - Before that, `classify_stderr` turned 410 into `Unavailable`, so this
     refusal could be shown as a removed video.
2. **Adaptive mode on servers that refuse more than 4 connections: fixed in 0.4.1.**
   Traced on 27 December, the same in 3 of 3 runs: of 4 refused connections, 2 were
   refused after the target had already dropped, waited for a change that had already
   happened, and kept their places. So 2 connections that were downloading left, and
   only 2 of 4 worked for about 1.3 s. A first fix, that a refused connection checks
   at once whether it is surplus, was not enough: CI on `766de71` failed on Windows,
   where a refusal arrived after a working connection had left. Now a connection that
   is downloading leaves only if those still waiting for an answer cannot cover the
   reduction (`Waiting` in `lib.rs`). Median 5.46 to 4.82 s, needless retries 2 to 0.
3. **Adaptive mode on throttled servers** is 40 % slower than aria2: it needs
   about 1.5 s to climb. A design choice, see section 3.
4. **Android: a file that finished without a window was missing from the media
   library: fixed in 0.4.1.** Tauri can call Kotlin only while there is a window. Now
   the download service, which needs none, reports the file too (`files` in `Status`,
   `android.rs`). The new check failed on all 4 emulators before (`568abd0`) and
   passes on all 4 after (`f55d556`).
5. **Android: the app could freeze with a blank screen: fixed in 0.4.1.** Also in 0.4.0.
   - Cause: Android builds a new window after some changes of settings (wallpaper
     colors just after boot, font size). `wry` gives work to Android's main thread
     through a queue of 8. Only that thread empties it, and while it builds the new
     window it also adds to it. With a full queue it waited for itself for ever. The
     thread list of a frozen app shows this.
   - Fix: a copy of wry 0.58.2 with a queue without limit, `src-tauri/patches/wry`.
     Its README says when to remove it. Not fixed in wry itself on 27 December.
   - Also: Tauri left the page of the old window running, up to 352 at once in the
     test. `MainActivity.onDestroy` now closes it. The "lost reply" of 25 and 27
     December was the test talking to such an old page; the user's page answered.
   - Measured with `tools/android/hang-test.mjs recreate`, Android 14 and 16 emulators:
     before 6 freezes in 811 new windows (run 52126241312), after 0 in 3,097 (run
     52128829045), and 0 in 106 restarts of Android. That second run still lists 15
     failures. 13 were recorded: in 12 the test spoke to a page that was closing or
     loading, and the app answered at once afterwards; in 1 Android ended the app
     because the test had cleared its data. 2 of the same kinds were not recorded.
   - Not seen or checked on a real phone.
   - The emulator test follows a new window only when Android's own log shows the
     change; a page that is silent for another reason fails it.
6. **A slow disk held up the whole engine: fixed in 0.4.1.** Also in 0.4.0. The main loop
   waited for each save of the progress (`writer.sync()`, every 250 ms). While the disk
   needed seconds, a pause was not noticed, progress stood still and no connection was
   added. Found because two engine tests failed together on a Windows runner (CI
   52140324924) after nothing had finished for 4.5 s. That this runner's disk was the
   slow part is the likely explanation, not proven. The save now runs beside the loop.
   Test: `a_slow_disk_does_not_hold_up_progress_or_pause`, failed before, passes now
   (not on Windows, it needs a named pipe). Old and new engine, alternating, Linux, no
   failed run, medians in seconds:

   | Case | Runs each | Adaptive, before / after | Fixed 8, before / after |
   |---|--:|--:|--:|
   | 50 MiB on 100 Mbit/s | 12 | 4.22 / 4.21 | 4.25 / 4.26 |
   | 12 Mbit/s per connection | 18 | 3.04 / 3.04 | 2.29 / 2.29 |
   | Refuses more than 4 connections | 18 | 4.82 / 4.86 | 4.70 / 4.68 |
   | Dropped connections and errors | 18 | 4.24 / 4.22 | 4.25 / 4.29 |
   | Killed after 2 s, then resumed | 36, fixed 12 | first 12: 4.44 / 4.62, next 24: 4.49 / 4.49 | 4.34 / 4.33 |
   | 1 GiB from memory, 7 to 8 Gbit/s | 20, fixed 40 | 1.07 / 1.08 | 1.11 / **1.15** |

   The last value is a real loss of 3.5 %, seen twice. Accepted: no real line is that
   fast, and the pause matters more. Its exact cause was not looked for.
7. **Real lines vary.** The same GitHub file came at 6 and at 1 Mbit/s in two
   Windows runs. Not explained; needs VELOCITY and curl back to back.
8. Sharing to VELOCITY on the owner's phone (first try) and the speed of the link
   check: changed in 0.3.0, **not confirmed by the owner yet**.
9. The installer is not signed, so SmartScreen warns. Playlists stop at 500 items.
   No sign-in support.
10. yt-dlp ages with the app. When sites change, a new release is the only update.

### Technical debt: documents that no longer match the code

- `ENGINE_DESIGN.md` section 5 and `API_CONTRACTS.md` say a checkpoint every 1 s; it is 250 ms.
- `ENGINE_DESIGN.md` section 1 opens with `bytes=0-0`; downloads use `bytes=0-`.
- `SECURITY.md` explains `freezePrototype` with Recharts, which is gone. Whether it
  can be enabled now is untested.
- `ROADMAP.md` item 1 describes the time before the first Windows run.
- `WINDOWS_VALIDATION.md` ends at 0.2.1. The folder `tests/` is empty.

## 8. Missing features

None of these exist: browser extensions; sign-in or cookies; scheduling; speed
limits; pasting many links at once; mirrors; code signing; automatic updates;
macOS or Linux packages; a confirmed Windows 11 run. A Play Store edition without
YouTube was discussed, not started. The Play Store's rules do not fit the full app.

## 9. Priorities, in order

1. The 403 on Android (section 7, item 1): fixed on a branch and confirmed on the
   owner's phone; waits for the yes to merge.
2. Full Windows validation of 0.4.0 with `validate.ps1` on a real PC.
3. The lost second on servers that refuse more than 4 connections.
4. Real downloads: VELOCITY and curl back to back on the owner's line, at least 5
   rounds, on two or more public files with published checksums.
5. Benchmarks against IDM, XDM and Motrix on Windows, or a written reason why a
   fair run is impossible.
6. The owner's phone: first share, link check speed, light theme.
7. The Android media scan without a window: done.
8. The outdated documents above.
9. Then features, chosen with the owner. Pasting many links and a speed limit are
   the smallest useful ones.

**Reusing the inspection connection is done** (commit `7c31adf`). Do not build it
again. `inspection_response_is_reused_no_extra_round_trip` proves that a download
over one connection sends exactly one request; it passed today. What remains is
to confirm the gain on a real line, as part of item 4.

## 10. Commands

Windows, first time (Rust with MSVC, Node 22 or later, pnpm 10, Visual Studio C++
Build Tools, FFmpeg, yt-dlp); the script installs what is missing:

```powershell
powershell -ExecutionPolicy Bypass -File tools\windows\validate.ps1 -InstallPrereqs
```

Everyday checks (any system):

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build -p velocity-app -p velocity-bench-server   # needed by the interface tests
cd apps/desktop
pnpm install --frozen-lockfile
pnpm typecheck && pnpm build
PW_CHANNEL=chrome pnpm test:e2e      # without PW_CHANNEL: Playwright's own browser
```

Run and package:

```sh
cd apps/desktop
pnpm tauri dev
pnpm tauri build                     # unsigned MSI and setup.exe, without yt-dlp and FFmpeg
# with them:
pwsh ../../tools/release-builder/fetch-sidecars.ps1 -Dest src-tauri/binaries
pnpm tauri build --config src-tauri/tauri.sidecars.conf.json
```

Benchmarks (nothing else running):

```sh
cargo build --release -p velocity-benchmark -p velocity-bench-server
./target/release/velocity-bench-server --addr 127.0.0.1:8090 &
VELOCITY_BENCH_TOOLS=velocity-adaptive,velocity-fixed-8,aria2-x16 \
  ./target/release/velocity-bench --only comp-conn-limited,comp-per-conn-capped --trials 10
```

Android is built by `.github/workflows/android.yml` on every push to `main` or
`android`; see [docs/ANDROID.md](docs/ANDROID.md).

**Publishing** (only after the owner says yes): set the version in `Cargo.toml`,
`apps/desktop/package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`;
write `docs/releases/vX.Y.Z.md`; wait for green runs on `main`; create the release
and its tag on github.com. The tag starts both builds, which attach the files in
about 20 minutes. If one fails on a busy download server, rerun the failed job.

## 11. Important files

| Path | Content |
|---|---|
| `crates/velocity-app/src/lib.rs` | Commands, queue, starting and finishing downloads |
| `crates/velocity-engine/src/lib.rs` | Transfer loop, workers, retries |
| `crates/velocity-engine/src/controller.rs` | Adaptive number of connections |
| `crates/velocity-engine/src/pool.rs`, `writer.rs`, `checkpoint.rs` | Work sharing, disk, resume |
| `crates/velocity-network/src/policy.rs`, `inspect.rs` | Address rules, first request |
| `crates/velocity-extractor/src/lib.rs` | Everything about yt-dlp |
| `crates/velocity-core/src/model.rs` | Engine defaults |
| `apps/desktop/src-tauri/src/desktop.rs`, `android.rs` | The two shells |
| `apps/desktop/src/styles/index.css`, `src/components/` | Design tokens and shared parts |
| `apps/desktop/src/features/extractor/errors.ts` | Texts for failed links |
| `apps/desktop/e2e/` | Interface tests |
| `tools/android/build-python.py` | Builds Python for Android from pinned sources |
| `tools/android/fetch-runtime.py`, `emulator-test.mjs` | Puts Python and FFmpeg into the app; phone tests |
| `tools/windows/validate.ps1` | Full check on a real PC |
| `.github/workflows/` | `ci.yml`, `release.yml`, `android.yml` |

The desktop app logs to `%LOCALAPPDATA%\com.velocity.downloader\logs`;
`VELOCITY_LOG=debug` gives more. Android is signed with the repository secret
`ANDROID_SIGNING`. The owner holds the only backup. Without that key no installed
app can be updated.

## 12. Constraints: do not break these

- No DRM circumvention, paywall bypass, sign-in theft, or getting around access
  controls, rate limits or access restrictions. The one exception, yt-dlp's
  browser impersonation on Android for public pages, is in `CLAUDE.md`.
- Cookies, request headers and signed links never reach the interface or the logs.
- Downloaded files are never run.
- Existing files are never overwritten. User data is looked at before anything
  destructive happens.
- Private network addresses stay blocked unless the user allows them.
- No release, upload or public post without the owner's explicit yes.
- No commit with code known to be broken, or with secrets.
- A failing test is fixed at its cause; its assertion is not weakened.
- Performance changes need measurements before and after, and passing tests.
- Results that do not exist are reported as missing, never estimated.
- Keep working: settings and history across updates, the `.velocity.json`
  checkpoint format, the database migrations, the Android package name
  `com.velocity.downloader` and its key.

---

## NEXT SESSION — IMMEDIATE ACTION PLAN

### First task: merge the new Android Python

**State.** The cause of the 403 is proven (section 7, item 1). The owner chose the
newer Python without `curl_cffi` on 26 December. It is built and tested on the
branch `android-impersonation`, code `21d8e4f`, and **not merged or released**.

**Phone check.** The owner installed the test APK (run 52013234736) and reported on
26 December that it works well. Asked again, they confirmed that the old downloads
are still listed and that a YouTube link works.

**Merged into `main` as 0.4.1** on 27 December; the owner asked to publish it, for
Windows and Android, if everything passed. All passed on `0411e45`: CI twice (run
52055094965), the Windows installer built, installed and started (run 52055093908),
and all four Android runs (run 52055094981). Only this document changed after that.
The first Android run on `main` (52056541825) then failed twice. The cause was a real
freeze, now found and fixed (section 7, item 5); the owner had asked for that before
publishing. Checks on `main` then showed the slow disk fault (section 7, item 6), also
fixed. With all fixes, on `13ad92d`: CI and all four Android runs passed. For `main`,
see the runs of its last commit on GitHub.
Claude's workspace may push branches but not tags (HTTP 403): the owner creates the
pre-release `v0.4.1` on github.com; the tag then builds and attaches the files. After
that, change the status line in `README.md`.

No 32-bit phone has run it. Do not imitate a browser in other ways, for example with
a false `User-Agent`.

### Second task: Windows validation of 0.4.0

Done on 26 and 27 December (section 6): all steps pass except Vimeo and the speed
test. Still open, by eye: the light theme and its title bar, the new icon in the
taskbar, and the history from before. The
speed test needs a server that this network reaches; proof.ovh.net failed in every
run. Solve that in the comparison with curl.

### Third task: the lost second on connection-limited servers: done

See section 7, item 2. Compared with the engine of `b0513d4`, alternating, medians in
seconds, no failed run:

| Case | Runs each | Adaptive, before / after | Fixed 8, before / after |
|---|--:|--:|--:|
| Refuses more than 4 connections | 12 | 5.46 / **4.82** | 4.71 / 4.69 |
| 12 Mbit/s per connection | 12 | 3.03 / 3.04 | 2.29 / 2.29 |
| 50 MiB on 100 Mbit/s | 20 | 4.21 / 4.21 | 4.25 / 4.25 |
| Dropped connections and errors | 12 | 4.23 / 4.22 | 4.40 / 4.26 |

The test `refused_connections_leave_and_working_ones_stay` failed before the fix. With
late refusals (`refuse_spread_ms` of the test server) it also failed after the first
fix, every time; now it passes, also 25 of 25 times with the processor overloaded.

### Then: real lines and competitors

- Back to back on the owner's PC: VELOCITY adaptive, VELOCITY with 8 connections,
  curl, aria2; rotate the order; two or more public files that allow testing; at
  least 5 rounds; SHA-256 of every file. Record the time, line and server.
- IDM, XDM and Motrix have no unattended mode that was found suitable. Time them by
  hand with the same files, at least 5 runs, or state that they were not compared.
- Publish wins and losses alike in `docs/BENCHMARKS.md`.
