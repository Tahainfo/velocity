// Drives the real app on an Android emulator or device (debug build: its page
// can be inspected through Chrome's debugging protocol). Needs adb, ffprobe and
// Node 22, see .github/workflows/android.yml.
//   node tools/android/emulator-test.mjs <debug.apk> <bench server port> [release.apk]
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import path from "node:path";

const [apk, port, releaseApk] = process.argv.slice(2);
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
  console.log(`stopped after 36 minutes\n${results.join("\n")}`);
  process.exit(1);
}, 36 * 60_000).unref();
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
function evaluate(expression, ms = 100_000) {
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
/** Connect to the page; again after each restart of the app. */
async function attach() {
  ws?.close();
  await until("the app's page", async () => {
    const id = pid();
    if (!id) return false;
    adb("forward", "tcp:9333", `localabstract:webview_devtools_remote_${id}`);
    const list = await (await fetch("http://127.0.0.1:9333/json", { signal: AbortSignal.timeout(5000) })).json();
    const target = list.find((t) => t.type === "page" && t.url.includes("tauri.localhost"));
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
let calls = 0;
async function call(cmd, args = {}) {
  const key = `r${++calls}`;
  const start = `((window.__r ??= {}).${key} = "waiting", window.__TAURI_INTERNALS__.invoke("velocity", ${JSON.stringify({ cmd, args })}).then(
    (ok) => (window.__r.${key} = JSON.stringify({ ok })), (e) => (window.__r.${key} = JSON.stringify({ error: e.code + ": " + (e.message ?? e) }))), 1)`;
  await evaluate(start, 10_000);
  for (const end = Date.now() + 100_000; Date.now() < end; ) {
    let r;
    try {
      r = await evaluate(`(() => { const r = window.__r?.${key} ?? "gone"; if (r !== "waiting") delete window.__r?.${key}; return r; })()`, 5000);
    } catch (e) {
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
function pull(p) {
  const local = path.join(OUT, "pulled" + path.extname(p));
  adb("pull", p, local);
  return local;
}
const streams = (f) => JSON.parse(execFileSync("ffprobe", ["-v", "error", "-show_streams", "-show_format", "-of", "json", f], { encoding: "utf8" }));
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

await step("local addresses are refused by default", async () => {
  const e = await call("inspect_url", { url: `${SRV}/file/10` }).then(() => null, (e) => e);
  if (!e) throw new Error("not refused");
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
  return `30 MB, sha256 equal, ${live?.activeConnections} connections while running`;
});


// ---- close the window while the process lives, open it again, ask at once
{
  await call("add_download", { url: `${SRV}/file/2000000000?seed=70&pool=z&pool_rate=300000` });
  await until("service", service, 10_000);
  const first = pid();
  let bad = 0, n = 0;
  const ask = async (cmd) => {
    const key = `s${nextId}`;
    await evaluate(`(window.__r ??= {}, window.__r.${key} = "waiting", window.__TAURI_INTERNALS__.invoke("velocity", { cmd: "${cmd}", args: {} }).then(() => (window.__r.${key} = "ok"), (e) => (window.__r.${key} = "error " + JSON.stringify(e))), 1)`, 10_000);
    for (const end = Date.now() + 8000; Date.now() < end; await sleep(40)) {
      const r = await evaluate(`window.__r?.${key} ?? "gone"`, 5000);
      if (r !== "waiting") return r;
    }
    return "LOST";
  };
  for (const end = Date.now() + 28 * 60_000; Date.now() < end && n < 80; n++) {
    const task = sh(`dumpsys activity activities`).match(new RegExp(`Task\\{[^}]*#(\\d+)[^}]*${PKG.replaceAll(".", "\\.")}`))?.[1];
    sh("input keyevent KEYCODE_HOME");
    sh(`am stack remove ${task} || cmd activity task remove ${task} || true`);
    await sleep(1200);
    adb("logcat", "-c");
    launch();
    try {
      await attach();
      const a = await ask("list_downloads");
      if (a !== "ok") {
        bad++;
        const again = [await ask("list_downloads"), await ask("app_info")];
        const dom = await evaluate("document.querySelector('#root').innerText.slice(0, 300).replaceAll('\\n', ' | ')", 5000);
        console.log(`BAD ${n}: ${a}; again: ${again}; page: ${dom}`);
        console.log(adb("logcat", "-d", "-v", "time").split("\n").filter((l) => /velocity|chromium|Tauri|RustStd|wry|AndroidRuntime/i.test(l)).slice(-60).map((l) => "   " + l.slice(0, 260)).join("\n"));
      }
    } catch (e) {
      bad++;
      console.log(`BAD ${n}: ${e.message}`);
    }
  }
  console.log(`STRESS ${bad} bad of ${n}, same process: ${pid() === first}`);
}
process.exit(0);
