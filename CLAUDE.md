# Working on VELOCITY

A download manager by Taha Ismaili. **Windows desktop first**, Android second.
Rust core and Tauri 2 shell, React and TypeScript interface.

**Read [PROJECT_HANDOFF.md](PROJECT_HANDOFF.md) before you start.** It has the
state, the known bugs, the priorities, the commands and the next task. Update it
when they change.

## Priorities

1. Correct, verified files and crash-safe resume
2. Speed and low resource use, proven by measurement
3. Everything else

When a change helps Android, make sure Windows keeps working, and the reverse.

## Before you change something

- Check `git status` and `git log`. Keep work you find; ask before discarding any.
- Read the existing code and its tests first. Search before you add: features such
  as reusing the inspection connection already exist.
- Documents can be out of date. The code and the tests decide.

## Honesty

- Never say that a feature works, a test passed or a platform is supported unless
  you ran it or read the run. Say where and on which commit.
- Keep "tested", "partly tested" and "not tested" apart. CI on a Windows runner is
  not a check on a real PC; an emulator is not a phone.
- Never invent or estimate benchmark numbers. Report losses too.
- Fix the cause of a failing test. Do not weaken its assertion.

## Architecture rules

- The core in `crates/` never depends on Tauri. Logic goes there, not in the shells.
- The interface shows backend state and sends commands. No downloads, file access
  or made-up data in it. Replies are checked by Zod (`src/lib/schemas.ts`).
- Network tasks never write to disk; the writer thread does. A checkpoint claims
  only flushed bytes.
- The two Cargo projects (root and `apps/desktop/src-tauri`) have their own lock files.

## Conventions

- Rust: `cargo fmt`, no clippy warnings, no `unsafe` except the measuring code in
  the benchmark. Errors carry a class (transient, rate-limited, permanent); retries
  use the class, not the text. Only yt-dlp's messages are matched as text.
- TypeScript: strict. Use the tokens of `src/styles/index.css` and the parts in
  `src/components/`. Check dark, light, desktop and phone widths, and keyboard use.
- Texts in the interface: short, plain English, and what to do next.
- Icons come from `tools/brand/make-icons.py`.
- One logical change per commit, with passing tests.

## Tests required

- Every bug fix gets a test that failed before it.
- Before a commit: format, clippy, `cargo test --workspace`; for the interface also
  typecheck, build and Playwright. Commands are in the handoff, section 10.
- Engine changes: before and after on the benchmark lab, alternating, at least 10
  runs, no profile more than 2 % slower without a stated reason.
- Android changes: the four emulator runs must pass.

## Security

- No circumvention of DRM, paywalls, sign-ins, access restrictions or rate limits.
- One exception, allowed by the owner on 26 December 2026: on Android, yt-dlp may
  use its own browser impersonation (`curl_cffi`), as the Windows version already
  does, for public pages only. Still forbidden: DRM, paywalls, sign-ins, CAPTCHAs,
  rate limits and private content.
- Cookies, headers and signed links stay in the backend and out of logs.
- Outside programs get argument lists, never a shell string.
- Private addresses stay blocked by default, on every redirect and DNS answer.
- Never run a downloaded file. Never overwrite an existing one.
- Never commit secrets. The Android key is only in the `ANDROID_SIGNING` secret.
- This repository is public: no personal links or paths in it.

## Only with the owner's explicit yes

Publishing a release, uploading or posting anything, deleting data, branches or
history, and changing what the app may do on websites.
