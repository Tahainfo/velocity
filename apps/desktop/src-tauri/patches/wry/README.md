# wry 0.58.2 with one change

Copy of <https://github.com/tauri-apps/wry>, release 0.58.2 from crates.io, MIT or
Apache 2.0, without its examples and tests. `Cargo.toml` of the app uses it through
`[patch.crates-io]`.

**The change**, marked `VELOCITY PATCH` in `src/android/main_pipe.rs`: the queue to
Android's main thread has no limit. With the limit of 8 the app could freeze for ever
when Android made its window again, for example after a change of wallpaper colors or
font size. Windows and Linux do not use that file.

When Tauri needs another version of wry: check whether the queue still is
`bounded(8)`. If not, delete this folder and the patch line. If so, copy the new
release and make the change again. CI fails when the patch is not in use.
