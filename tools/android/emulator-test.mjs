// Drives the real app on an Android emulator or device (debug build: its page
// can be inspected through Chrome's debugging protocol). Needs adb, ffprobe and
// Node 22, see .github/workflows/android.yml.
//   node tools/android/emulator-test.mjs <debug.apk> <bench server port> [release.apk [published.apk]]
// published.apk: an older release with the same key, to test the update.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";

const [apk, port, releaseApk, publishedApk] = process.argv.slice(2);
const PKG = "com.velocity.downloader";
const DIR = "/storage/emulated/0/Download/VELOCITY";
const SRV = `http://10.0.2.2:${port}`; // the computer that runs the emulator
const HOST = `http://127.0.0.1:${port}`;
const OUT = path.resolve("android-results");
fs.mkdirSync(OUT, { recursive: true });

const adb = (...a) => execFileSync("adb", a, { encoding: "utf8", maxBuffer: 1 << 28 });
const sh = (c) => adb("shell", c);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const sha = (b) => createHash("sha256").update(b).digest("hex");
const q = (s) => `'${s.replaceAll("'", `'\\''`)}'`;
let shots = 0;
const shot = (n) => fs.writeFileSync(path.join(OUT, `${String(++shots).padStart(2, "0")}-${n}.png`), execFileSync("adb", ["exec-out", "screencap", "-p"], { maxBuffer: 1 << 28 }));
const until = async (what, f, ms = 60_000) => {
  const end = Date.now() + ms;
  let last;
  while (Date.now() < end) {
    try {
      const v = await f();
      if (v) return v;
    } catch (e) {
      last = e;
    }
    await sleep(500);
  }
  throw new Error(`timeout: ${what}${last ? ` (${last.message})` : ""}`);
};

const results = [];
let failed = 0;
setTimeout(() => {
  console.log(`stopped after 22 minutes\n${results.join("\n")}`);
  process.exit(1);
}, 22 * 60_000).unref();
async function step(name, f, { informative = false } = {}) {
  const t = Date.now();
  try {
    const note = (await f()) ?? "";
    results.push(`PASS  ${name}  ${note}  [${((Date.now() - t) / 1000).toFixed(1)} s]`);
  } catch (e) {
    if (!informative) failed++;
    console.log(e.stack?.slice(0, 1500));
    results.push(`${informative ? "INFO" : "FAIL"}  ${name}: ${e.message.slice(0, 600)}`);
    try {
      shot("problem");
      // a failed step must not break the following ones
      wake();
      launch();
      await attach();
      for (const d of await call("list_downloads")) if (!["completed", "failed", "cancelled"].includes(d.state)) await call("cancel", { id: d.id });
      console.log((await call("recent_logs", { lines: 12 })).lines.join("\n"));
    } catch (e2) {
      console.log("recovery:", e2.message);
    }
  }
  console.log(results.at(-1));
}

// ---- the app's page
let ws;
let nextId = 1;
const limit = (ms, what, p) => {
  let t;
  return Promise.race([p, new Promise((_, no) => (t = setTimeout(() => no(new Error(`no answer in ${ms / 1000} s: ${what}`)), ms)))]).finally(() => clearTimeout(t));
};
function ask(expression, ms) {
  const id = nextId++;
  const socket = ws;
  const answer = new Promise((yes, no) => {
    const on = (m) => {
      const d = JSON.parse(m.data);
      if (d.id !== id) return;
      socket.removeEventListener("message", on);
      const bad = d.error?.message ?? d.result.exceptionDetails?.exception?.description;
      if (bad) no(new Error(bad));
      else yes(d.result.result.value);
    };
    socket.addEventListener("message", on);
    socket.onclose = () => no(new Error("page closed"));
    socket.send(JSON.stringify({ id, method: "Runtime.evaluate", params: { expression, userGesture: true, awaitPromise: true, returnByValue: true } }));
  });
  return limit(ms, expression.slice(0, 80), answer);
}
let attaching = false;
/**
 * Run something in the page. Android can replace the window, on a new emulator soon
 * after its start; the page of the old one is then closed. Go to the new page then,
 * but only if Android's own log says so: any other silence is a fault of the app.
 */
async function evaluate(expression, ms = 100_000) {
  try {
    return await ask(expression, ms);
  } catch (e) {
    if (attaching || !/^no answer|^page closed/.test(e.message) || !(await replaced())) throw e;
    await moveOn();
    throw new Error(`Android replaced the window (${e.message})`);
  }
}
const windowChanges = () => sh("logcat -b events -d").split("\n").filter((l) => /wm_relaunch_(resume_)?activity/.test(l) && l.includes(PKG));
let known = 0;
/** Go to the page of the new window. */
async function moveOn() {
  const log = windowChanges();
  if (log.length <= known) throw new Error("the page was replaced, but Android's log has no change of the window");
  console.log(`Android replaced the window: ${log.at(-1).trim()}`);
  await attach();
}
/** Connect to the page; again after each restart of the app. */
async function attach() {
  attaching = true;
  try {
    await findPage();
    known = windowChanges().length;
  } finally {
    attaching = false;
  }
}
async function findPage() {
  ws?.close();
  await until("the app's page", async () => {
    const id = pid();
    if (!id) return false;
    adb("forward", "tcp:9333", `localabstract:webview_devtools_remote_${id}`);
    const list = await (await fetch("http://127.0.0.1:9333/json", { signal: AbortSignal.timeout(5000) })).json();
    // The page of a window that was swiped away can stay listed for a while. It
    // gets no more answers: use the one that belongs to a window.
    const inWindow = (t) => JSON.parse(t.description || "{}").attached;
    const target = list.find((t) => t.type === "page" && t.url.includes("tauri.localhost") && inWindow(t));
    if (!target) return false;
    const s = new WebSocket(target.webSocketDebuggerUrl);
    await limit(5000, "connection", new Promise((yes, no) => ((s.onopen = yes), (s.onerror = () => no(new Error("connection refused"))))));
    ws = s;
    return (await evaluate("document.querySelector('h1')?.textContent ?? ''", 5000)) !== "";
  });
}
const heading = () => evaluate("document.querySelector('h1').textContent", 5000);
/** Click the visible button (or radio) with this exact name. */
const click = (name, within = "body") =>
  until(`button "${name}"`, () =>
    evaluate(`(() => {
      const b = [...document.querySelectorAll(${JSON.stringify(within)} + " button")].find((b) => {
        const text = (b.getAttribute("aria-label") ?? b.innerText).trim();
        // the Downloads tab also shows a number
        return b.offsetParent && !b.disabled && (text === ${JSON.stringify(name)} || text.replace(/^\\d+\\s+|\\s+\\d+$/g, "") === ${JSON.stringify(name)});
      });
      b?.click();
      return Boolean(b);
    })()`, 5000), 15_000);
const tab = (name) => click(name, "nav[aria-label=Tabs]");
const fill = (label, text) =>
  until(`field "${label}"`, () => evaluate(`(() => {
    const i = document.querySelector('input[aria-label=' + ${JSON.stringify(JSON.stringify(label))} + ']');
    if (!i) return false;
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(i, ${JSON.stringify(text)});
    i.dispatchEvent(new Event("input", { bubbles: true }));
    return true;
  })()`, 5000), 10_000);
// The page keeps the answer and the test asks for it, because the debugging
// connection itself sometimes goes silent. An answer that the app never gives
// still fails here after 100 seconds.
const READS = new Set(["list_downloads", "stats", "get_settings", "app_info", "diagnostics", "recent_logs", "inspect_url", "media_probe"]);
const pages = async () => (await (await fetch("http://127.0.0.1:9333/json", { signal: AbortSignal.timeout(5000) })).json()).filter((t) => t.type === "page");
const replaced = async () => {
  const list = await pages().catch(() => []);
  return list.some((t) => t.webSocketDebuggerUrl !== ws.url && JSON.parse(t.description || "{}").attached);
};
let calls = 0;
async function call(cmd, args = {}) {
  const key = `r${++calls}`;
  const start = `((window.__r ??= {}).${key} = "waiting", window.__TAURI_INTERNALS__.invoke("velocity", ${JSON.stringify({ cmd, args })}).then(
    (ok) => (window.__r.${key} = JSON.stringify({ ok })), (e) => (window.__r.${key} = JSON.stringify({ error: e.code + ": " + (e.message ?? e) }))), 1)`;
  const askAgain = () => {
    if (!READS.has(cmd)) throw new Error(`${cmd}: Android replaced the window`);
    return call(cmd, args);
  };
  const page = ws.url;
  try {
    await evaluate(start, 10_000);
  } catch (e) {
    if (ws.url === page) throw e;
    return askAgain();
  }
  let look = Date.now() + 5_000;
  for (const end = Date.now() + 100_000; Date.now() < end; ) {
    let r;
    // Android can replace the window, on a new emulator soon after its start. The
    // reply then goes to the new page: ask again there, if asking twice is harmless.
    if (Date.now() > look) {
      look = Date.now() + 5_000;
      if (await replaced()) {
        await moveOn();
        return askAgain();
      }
    }
    try {
      r = await evaluate(`(() => { const r = window.__r?.${key} ?? "gone"; if (r !== "waiting") delete window.__r?.${key}; return r; })()`, 5000);
    } catch (e) {
      if (ws.url !== page) return askAgain();
      console.log(`debugging connection lost during ${cmd} (${e.message}), connecting again`);
      await attach();
      continue;
    }
    if (r === "waiting") {
      await sleep(50);
      continue;
    }
    if (r === "gone") throw new Error(`${cmd}: the page was loaded again`);
    const { ok, error } = JSON.parse(r);
    if (error) throw new Error(`${cmd}: ${error}`);
    return ok;
  }
  throw new Error(`${cmd}: the app gave no answer in 100 s`);
}
const wake = () => {
  sh("input keyevent KEYCODE_WAKEUP");
  sh("wm dismiss-keyguard");
};
const find = async (test) => (await call("list_downloads")).find(test);
const done = (test, ms) =>
  until(
    "download to complete",
    async () => {
      const d = await find(test);
      if (d?.state === "failed") throw Object.assign(new Error(`download failed: ${d.error}`), { fatal: true });
      return d?.state === "completed" && d;
    },
    ms,
  );
/** Other apps find a file only when Android's media library knows it, with its size. */
const inLibrary = async (name, size) => {
  const rows = () => sh("content query --uri content://media/external/file --projection _data:_size").split("\n").filter((l) => l.includes(name));
  try {
    await until(name, () => rows().some((l) => new RegExp(`_size=${size}\\b`).test(l)), 20_000);
  } catch {
    throw new Error(`not in Android's media library with ${size} bytes: ${rows().join(" ") || "not listed"}`);
  }
};
function pull(p) {
  const local = path.join(OUT, "pulled" + path.extname(p));
  adb("pull", p, local);
  return local;
}
const streams = (f) => JSON.parse(execFileSync("ffprobe", ["-v", "error", "-show_streams", "-show_format", "-of", "json", f], { encoding: "utf8" }));
/** Restart the emulator's debugging service as root or not. It sometimes stays offline. */
const debugAs = (who) =>
  until(`adb ${who}`, () => {
    try {
      adb(who);
      execFileSync("adb", ["wait-for-device"], { timeout: 15_000 });
      return (sh("id -u").trim() === "0") === (who === "root");
    } catch (e) {
      console.log(`adb ${who}: ${e.message}`);
      try { adb("reconnect", "offline"); } catch {}
      throw e;
    }
  }, 90_000);
const launch = () => sh(`am start -W -n ${PKG}/.MainActivity`);
const share = (text) => sh(`am start -W -a android.intent.action.SEND -t text/plain -n ${PKG}/.MainActivity --es android.intent.extra.TEXT ${q(text)}`);
const pid = () => sh(`pidof ${PKG} || true`).trim();
const service = () => /isForeground=true/.test(sh(`dumpsys activity services ${PKG}/.DownloadService`));

const sdk = Number(sh("getprop ro.build.version.sdk"));
console.log(`Android ${sh("getprop ro.build.version.release").trim()} (API ${sdk}), ${sh("getprop ro.product.cpu.abi").trim()}`);
adb("install", "-r", apk);
if (sdk <= 29) for (const p of ["WRITE", "READ"]) sh(`pm grant ${PKG} android.permission.${p}_EXTERNAL_STORAGE`);
if (sdk >= 33) sh(`pm grant ${PKG} android.permission.POST_NOTIFICATIONS`);
adb("logcat", "-c");

await step("app starts and shows its home screen", async () => {
  const t = launch().match(/TotalTime: (\d+)/)?.[1];
  await attach();
  const i = await call("app_info");
  if (i.platform !== "android") throw new Error(JSON.stringify(i));
  shot("home");
  return `version ${i.version}, activity shown after ${t} ms`;
});

await step("bundled yt-dlp and FFmpeg run", async () => {
  const d = await call("diagnostics");
  if (!d.ytdlp.version || !d.ffmpeg.version) throw new Error(JSON.stringify([d.ytdlp, d.ffmpeg]));
  const log = (await call("recent_logs", { lines: 50 })).lines.find((l) => l.includes("tools ready"));
  return `yt-dlp ${d.ytdlp.version}, ${d.ffmpeg.version.slice(0, 30)}, unpacked: ${log?.match(/ms=\d+/)}`;
});

await step("bundled Python is the one we build, with all its parts", async () => {
  const code = "import sys, ssl, sqlite3, zlib, bz2, lzma, ctypes, hashlib, mutagen; from Cryptodome.Cipher import AES; assert len(AES.new(bytes(16), AES.MODE_CBC, bytes(16)).decrypt(bytes(16))) == 16; ssl.create_default_context().load_verify_locations(ssl.get_default_verify_paths().cafile); print(sys.version.split()[0], ssl.OPENSSL_VERSION)";
  const script = `P=$(find . -name velocity-python | head -1); D=$(dirname $P); U=$D/python-files/usr; LD_LIBRARY_PATH=$U/lib PYTHONHOME=$U SSL_CERT_FILE=$U/etc/tls/cert.pem $P -c "${code}" 2>&1`;
  const out = sh(`run-as ${PKG} sh -c ${q(script)}`).trim();
  if (!/^3\.14\.\d+ OpenSSL 4\./.test(out)) throw new Error(out);
  return out;
});

await step("local addresses are refused by default", async () => {
  const e = await call("inspect_url", { url: `${SRV}/file/10` }).then(() => null, (e) => e);
  if (!e?.message.includes("blocked by network policy")) throw new Error(e ? `not the expected refusal: ${e.message}` : "not refused");
  return e.message;
});
await call("save_settings", { settings: { ...(await call("get_settings")), allowPrivateNetwork: true } });

await step("file download typed into the app, over several connections, is intact", async () => {
  await tab("Downloads");
  // the Home screen has the same field and fades out first
  await until("Downloads screen", () => evaluate("[...document.querySelectorAll('h1')].map((h) => h.textContent).join() === 'Downloads'", 5000), 10_000);
  await fill("URL", `${SRV}/file/30000000?seed=5&pool=a&pool_rate=6000000`);
  await click("Download");
  await sleep(2500);
  const live = (await find((d) => d.url.includes("seed=5")))?.live;
  shot("downloading");
  const d = await done((d) => d.url.includes("seed=5"));
  if (!d.finalPath.startsWith(DIR)) throw new Error(d.finalPath);
  const want = sha(Buffer.from(await (await fetch(`${HOST}/file/30000000?seed=5`)).arrayBuffer()));
  if (sha(fs.readFileSync(pull(d.finalPath))) !== want) throw new Error("content differs");
  await inLibrary("fixture-5-30000000", 30_000_000);
  return `30 MB, sha256 equal, ${live?.activeConnections} connections while running`;
});

await step("download goes on in the background", async () => {
  await call("add_download", { url: `${SRV}/file/60000000?seed=6&pool=b&pool_rate=800000` });
  await until("service", service, 10_000);
  sh("input keyevent KEYCODE_HOME");
  await sleep(1500);
  shot("launcher");
  sh("cmd statusbar expand-notifications");
  await sleep(2500);
  shot("notification");
  sh("cmd statusbar collapse");
  sh("input keyevent KEYCODE_SLEEP");
  await sleep(45_000);
  if (!service()) throw new Error("service stopped too early");
  wake();
  launch();
  await attach();
  const mid = await find((d) => d.url.includes("seed=6"));
  if (mid.downloadedBytes < 25e6) throw new Error(`only ${mid.downloadedBytes} bytes after 47 s`);
  const d = await done((d) => d.url.includes("seed=6"));
  const want = sha(Buffer.from(await (await fetch(`${HOST}/file/60000000?seed=6`)).arrayBuffer()));
  if (sha(fs.readFileSync(pull(d.finalPath))) !== want) throw new Error("content differs");
  await until("service to stop", () => !service(), 10_000);
  return `60 MB with the screen off, sha256 equal; service stopped afterwards; ${mid.downloadedBytes} bytes on waking`;
});

await step("download goes on after swiping the app away; the app opens again", async () => {
  await call("add_download", { url: `${SRV}/file/40000000?seed=7&pool=c&pool_rate=2500000` });
  await until("service", service, 10_000);
  const before = pid();
  const task = sh(`dumpsys activity activities`).match(new RegExp(`Task\\{[^}]*#(\\d+)[^}]*${PKG.replaceAll(".", "\\.")}`))?.[1];
  sh("input keyevent KEYCODE_HOME");
  sh(`am stack remove ${task} || cmd activity task remove ${task} || true`);
  await sleep(6000);
  if (pid() !== before) throw new Error(`process ${before} -> ${pid() || "gone"}`);
  const tasks = sh("dumpsys activity activities");
  if (new RegExp(`ActivityRecord\\{[^}]*${PKG}/`).test(tasks)) throw new Error("the window is still there: the test did not close it");
  // finishes without a window; Android shows the result
  await until("the service to finish", () => !service(), 40_000);
  const notes = sh("dumpsys notification --noredact");
  if (!notes.includes("fixture-7-40000000.bin")) throw new Error("no notification about the finished download");
  sh("cmd statusbar expand-notifications");
  await sleep(1500);
  shot("finished-notification");
  sh("cmd statusbar collapse");
  launch();
  await attach();
  shot("reopened");
  const e = await find((d) => d.url.includes("seed=7"));
  if (e.state !== "completed") throw new Error(`state ${e.state}`);
  const want = sha(Buffer.from(await (await fetch(`${HOST}/file/40000000?seed=7`)).arrayBuffer()));
  if (sha(fs.readFileSync(pull(e.finalPath))) !== want) throw new Error("content differs");
  await inLibrary("fixture-7-40000000", 40_000_000);
  return `40 MB, sha256 equal, finished without a window in the same process (${before})`;
});

// A change of the font size makes Android build a new window, like a change of the
// wallpaper colors. The app could freeze then, and the old page went on.
await step("Android replaces the window during a download, again and again", async () => {
  await attach();
  await call("add_download", { url: `${SRV}/file/60000000?seed=31&pool=window&pool_rate=2500000` });
  const mine = (d) => d.url.includes("pool=window");
  const before = windowChanges().length;
  for (let i = 0; i < 12; i++) {
    if (i) await attach(); // the page before is closed
    // many replies on their way at the moment of the change
    await evaluate(`(() => { for (let i = 0; i < 60; i++) window.__TAURI_INTERNALS__.invoke("velocity", { cmd: "list_downloads", args: {} }).catch(() => {}); return 1; })()`, 5000);
    sh(`settings put system font_scale ${i % 2 ? "1.0" : "1.15"}`);
    // the page of the old window can still be listed for a moment
    await until("a new window", replaced, 20_000);
  }
  await attach();
  if ((await heading()) === "") throw new Error("empty page");
  const changes = windowChanges().length - before;
  if (changes < 12) throw new Error(`Android's log has only ${changes} new windows`);
  const d = await done(mine, 120_000);
  const old = (await pages()).length - 1;
  if (old) throw new Error(`${old} old pages are still running`);
  const want = sha(Buffer.from(await (await fetch(`${HOST}/file/60000000?seed=31`)).arrayBuffer()));
  if (sha(fs.readFileSync(pull(d.finalPath))) !== want) throw new Error("content differs");
  return `${changes} new windows, sha256 equal, no old page left`;
});

await step("pause and resume", async () => {
  const d = await call("add_download", { url: `${SRV}/file/20000000?seed=8&pool=d&pool_rate=3000000` });
  await sleep(2500);
  await call("pause", { id: d.id });
  const p = await until("paused", async () => { const x = await find((x) => x.id === d.id); return x.state === "paused" && x; });
  await call("resume", { id: d.id });
  await done((x) => x.id === d.id);
  return `paused at ${p.downloadedBytes} bytes`;
});

const addVideo = async (url, preset = "best") => {
  const info = await call("media_probe", { url });
  if (info.kind !== "video") throw new Error(`not a video: ${info.kind}`);
  return [info, await call("add_media_download", { url, preset, title: info.title, thumbnail: info.thumbnail, formatId: null, formatHasAudio: true, info: {} })];
};

await step("separate video and audio (DASH) are merged by FFmpeg", async () => {
  const [, d] = await addVideo(`${SRV}/static/dash/manifest.mpd`);
  const e = await done((x) => x.id === d.id, 120_000);
  const p = streams(pull(e.finalPath));
  const kinds = p.streams.map((s) => s.codec_type).sort().join();
  if (kinds !== "audio,video") throw new Error(kinds);
  return `${path.basename(e.finalPath)}, ${p.format.duration} s`;
});

await step("video with Arabic and special characters in its title", async () => {
  const [i, d] = await addVideo(`${SRV}/static/page.html`);
  const e = await done((x) => x.id === d.id, 120_000);
  streams(pull(e.finalPath));
  return `${i.title} -> ${path.basename(e.finalPath)}`;
});

await step("sound only (MP3/M4A) from a video", async () => {
  const [, d] = await addVideo(`${SRV}/static/clip.mp4`, "audio_only");
  const e = await done((x) => x.id === d.id, 120_000);
  const p = streams(pull(e.finalPath));
  if (p.streams.some((s) => s.codec_type === "video")) throw new Error("still has video");
  return path.basename(e.finalPath);
});

await step("completed video opens in another app", async () => {
  const d = await find((x) => x.finalPath?.includes("dash") || x.url.includes("manifest.mpd"));
  await call("open_path", { id: d.id, reveal: false });
  await sleep(4000);
  const top = sh("dumpsys activity activities").match(/(?:topResumedActivity|mResumedActivity)[^\n]*/)?.[0] ?? "";
  shot("opened");
  sh("input keyevent KEYCODE_HOME");
  launch();
  await attach();
  if (top.includes(PKG)) throw new Error(`still in VELOCITY: ${top}`);
  return top.match(/ (\S+\/\S+)/)?.[1] ?? top;
});

await step("finished files are in Android's media library", async () => {
  const r = await until("media library", () => {
    const t = sh(`content query --uri content://media/external/video/media --projection _data`);
    return t.includes("Download/VELOCITY") && t;
  }, 20_000);
  return `${r.split("\n").filter((l) => l.includes("VELOCITY")).length} videos listed`;
});

await step("link shared by another app, VELOCITY open", async () => {
  share(`Look at this ${SRV}/file/2000000?seed=9 nice`);
  await done((d) => d.url.includes("seed=9"));
});

await step("link shared by another app, VELOCITY closed", async () => {
  sh(`am force-stop ${PKG}`);
  share(`${SRV}/file/2000000?seed=10`);
  await attach();
  await done((d) => d.url.includes("seed=10"));
  // taken once: opening the app again must not add it a second time
  sh("input keyevent KEYCODE_HOME");
  launch();
  await sleep(2000);
  const n = (await call("list_downloads")).filter((d) => d.url.includes("seed=10")).length;
  if (n !== 1) throw new Error(`added ${n} times`);
});

// A video link the way YouTube shares it. Google blocks the test machines, so what
// counts here is that the app opens it at once, whatever state it was in.
const YT = "https://youtu.be/aqz-KE-bpKQ?si=Abc123";
const shareVideo = () => sh(`am start -W -a android.intent.action.SEND -t text/plain -f 0x10000000 -n ${PKG}/.MainActivity --es android.intent.extra.TEXT ${q(`Big Buck Bunny ${YT}`)}`);
const opened = async (url = YT) => {
  await attach();
  await until("the video screen with the link", () =>
    evaluate(`[...document.querySelectorAll("h1")].map((h) => h.textContent).join() + "|" + document.querySelector('input[aria-label="Video URL"]')?.value === "Video extractor|${url}"`, 5000), 12_000);
};
const settled = () => until("the link to be done", async () => (await call("shared_url")) === null, 100_000);

await step("shared video link, first try: app closed, killed by Android, in the background, on screen", async () => {
  sh(`am force-stop ${PKG}`);
  shareVideo();
  await opened();
  await settled();
  sh("input keyevent KEYCODE_HOME");
  await sleep(2500);
  sh(`am kill ${PKG}`);
  await sleep(1500);
  if (pid()) throw new Error("the process is still there: nothing tested");
  shareVideo();
  await opened();
  await tab("Home");
  sh("input keyevent KEYCODE_HOME");
  await sleep(2500);
  shareVideo();
  await opened();
  await tab("Home");
  shareVideo(); // the same link again, with the app on screen
  await opened();
  await settled();
});

await step("shared link survives the page being loaded again", async () => {
  // This server takes 12 s to answer, so the link is certainly still being checked
  // when the page is loaded again. YouTube's answer may come just before that.
  const slow = `${SRV}/static/dash/manifest.mpd?latency_ms=12000`;
  sh(`am force-stop ${PKG}`);
  share(slow);
  await opened(slow);
  if ((await call("shared_url"))?.url !== slow) throw new Error("the link is already done: nothing tested");
  await evaluate("location.reload()", 5000).catch(() => {});
  await sleep(500);
  await opened(slow);
  if ((await call("shared_url"))?.url !== slow) throw new Error("the link was dropped before it was read");
  await settled();
  await evaluate("location.reload()", 5000).catch(() => {});
  await sleep(2500);
  await attach();
  if ((await heading()) !== "Dashboard") throw new Error("a finished share was opened again");
});

await step("yt-dlp is loaded before it is needed", async () => {
  const times = [];
  for (const warm of [false, true]) {
    if (warm) {
      await call("media_warm_up");
      await sleep(4000);
    }
    const t = Date.now();
    await call("media_probe", { url: `${SRV}/static/clip.mp4` });
    times.push(Date.now() - t);
  }
  const log = (await call("recent_logs", { lines: 300 })).lines.filter((l) => l.includes("link checked"));
  console.log(log.map((l) => l.replace(/^.*link checked/, "link checked")).join("\n"));
  if (!log.at(-1).includes("was_warm=true")) throw new Error("not used");
  return `answer after ${times[0]} ms, with preloading ${times[1]} ms`;
});

await step("back returns to the last screen, then leaves the app running", async () => {
  await tab("History");
  await sleep(700);
  shot("history");
  sh("input keyevent KEYCODE_BACK");
  await until("previous screen", async () => (await heading()) !== "History", 5000);
  for (let i = 0; i < 8 && sh("dumpsys activity activities").match(/(?:topResumedActivity|mResumedActivity)[^\n]*/)?.[0].includes(PKG); i++) {
    sh("input keyevent KEYCODE_BACK");
    await sleep(1200);
  }
  if (!pid()) throw new Error("process ended");
  launch();
  await attach();
});

await step("other screens", async () => {
  await tab("Downloads");
  await sleep(600);
  shot("downloads");
  for (const s of ["Settings", "Diagnostics"]) {
    await tab("More");
    await tab(s);
    await sleep(1500);
    shot(s.toLowerCase());
  }
});

await step("light theme, also after a restart", async () => {
  const theme = async (t) => call("save_settings", { settings: { ...(await call("get_settings")), theme: t } });
  const light = () => evaluate("document.documentElement.classList.contains('light')", 5000);
  await theme("light");
  for (let i = 0; i < 2; i++) {
    sh(`am force-stop ${PKG}`);
    launch();
    await attach();
    await until("the light theme", light, 10_000);
    // the system bars follow: an error here means the Kotlin side refused
    await call("window_theme", { theme: "light", light: true });
  }
  await sleep(800);
  shot("light");
  await theme("dark");
  sh(`am force-stop ${PKG}`);
  launch();
  await attach();
  await until("the dark theme", async () => !(await light()), 10_000);
});

await step("real website: Wikimedia Commons video", async () => {
  const url = "https://commons.wikimedia.org/wiki/File:What_is_Creative_Commons%3F.webm";
  await tab("Video");
  await fill("Video URL", url);
  await click("Inspect");
  await until("video details", () => evaluate("Boolean(document.querySelector('[data-testid=media-title]'))"), 90_000);
  await sleep(1500);
  shot("video");
  await click("480p");
  await evaluate("document.querySelector('[data-testid=media-download]').click()");
  const d = await done((d) => d.url === url, 240_000);
  const p = streams(pull(d.finalPath));
  return `${path.basename(d.finalPath)}, ${(p.format.size / 1e6).toFixed(1)} MB, ${p.format.duration} s`;
}, { informative: true });

await step("real website: YouTube", async () => {
  const [i, d] = await addVideo("https://www.youtube.com/watch?v=aqz-KE-bpKQ", "p480");
  await done((x) => x.id === d.id, 300_000);
  return i.title;
}, { informative: true });

await step("no crash in the system log", async () => {
  const log = adb("logcat", "-d");
  fs.writeFileSync(path.join(OUT, "logcat.txt"), log);
  console.log(log.split("\n").filter((l) => /VelocityPlugin|DownloadService|ForegroundService|velocity.*(denied|Exception)/.test(l)).slice(-25).join("\n"));
  const bad = log.split("\n").filter((l) => /FATAL EXCEPTION|Fatal signal|ANR in com\.velocity/.test(l));
  if (bad.length) throw new Error(bad.slice(0, 5).join(" | "));
});

try {
  fs.writeFileSync(path.join(OUT, "velocity.log"), (await call("recent_logs", { lines: 400 })).lines.join("\n"));
} catch {}
// The release build is what people install. Its page cannot be inspected, so
// this goes through the front door: share a link, look at the saved file.
if (releaseApk)
  await step("release build: installs, starts, unpacks its tools and saves a shared link over HTTPS", async () => {
    adb("uninstall", PKG);
    sh(`rm -rf ${DIR}`);
    adb("install", releaseApk);
    if (sdk >= 33) sh(`pm grant ${PKG} android.permission.POST_NOTIFICATIONS`);
    adb("logcat", "-c");
    share("https://github.com/Tahainfo/velocity/releases/download/v0.2.1/SHA256SUMS.txt");
    const file = `${DIR}/SHA256SUMS.txt`;
    await until("the file", () => sh(`cat ${file} 2>/dev/null || true`).includes("VELOCITY_0.2.1_x64-setup.exe"), 60_000);
    await debugAs("root");
    const log = await until("tools ready", () => sh(`cat $(find /data/data/${PKG} -name velocity.log)`).match(/tools ready.*|could not be prepared.*/)?.[0], 60_000);
    if (!log.startsWith("tools ready")) throw new Error(log);
    if (/FATAL EXCEPTION|Fatal signal/.test(adb("logcat", "-d"))) throw new Error("crash in the log");
    shot("release");
    return log;
  });

// What the owner of a phone does: install the new version over the old one.
if (releaseApk && publishedApk)
  await step("update from the published version keeps downloads", async () => {
    // Not as root: Android would not notice that the files are gone, and would
    // keep their names for the removed app ("Operation not permitted").
    await debugAs("unroot");
    adb("uninstall", PKG);
    sh(`rm -rf ${DIR}`);
    adb("install", publishedApk);
    if (sdk >= 33) sh(`pm grant ${PKG} android.permission.POST_NOTIFICATIONS`);
    const url = (v) => `https://github.com/Tahainfo/velocity/releases/download/${v}/SHA256SUMS-android.txt`;
    const file = `${DIR}/SHA256SUMS-android.txt`;
    share(url("v0.3.0"));
    await until("the file of the old version", () => sh(`cat ${file} 2>/dev/null || true`).includes("VELOCITY_0.3.0_"), 90_000);
    await debugAs("root"); // to read the app's database
    const before = sh(`cat ${file}`);
    const history = () => {
      const local = path.join(OUT, "pulled-db");
      fs.rmSync(local, { recursive: true, force: true });
      const dir = path.posix.dirname(sh(`find /data/data/${PKG} -name velocity.db`).trim());
      fs.mkdirSync(local);
      for (const f of sh(`ls ${dir}`).split(/\s+/).filter((f) => f.startsWith("velocity.db"))) adb("pull", `${dir}/${f}`, path.join(local, f));
      const db = new DatabaseSync(path.join(local, "velocity.db"));
      const rows = db.prepare("SELECT id, url, state FROM downloads ORDER BY id").all();
      db.close();
      return rows;
    };
    const old = await until("the old entry", () => { const h = history(); return h.length === 1 && h[0].state === "completed" && h; });
    sh(`am force-stop ${PKG}`);
    adb("install", "-r", releaseApk); // fails if the key or the version does not fit
    adb("logcat", "-c");
    share(url("v0.4.0"));
    const rows = await until("the entry of the new version", () => { const h = history(); return h.length === 2 && h.every((d) => d.state === "completed") && h; }, 90_000);
    if (!rows.some((d) => d.id === old[0].id && d.url === old[0].url)) throw new Error("the old entry is gone");
    if (sh(`cat ${file}`) !== before) throw new Error("the old file was changed");
    if (/FATAL EXCEPTION|Fatal signal/.test(adb("logcat", "-d"))) throw new Error("crash in the log");
    shot("updated");
    return `${old.length} old download kept, 1 new added`;
  });

for (const f of fs.readdirSync(OUT)) if (f.startsWith("pulled")) fs.rmSync(path.join(OUT, f), { recursive: true });
fs.writeFileSync(path.join(OUT, "results.txt"), results.join("\n") + "\n");
console.log(`\n${results.join("\n")}\n\n${failed ? `${failed} FAILED` : "all required checks passed"}`);
process.exit(failed ? 1 : 0);
