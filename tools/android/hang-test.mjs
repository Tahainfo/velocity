// Looks for starts of the Android app that stay blank, and for replies to the
// page that never come. Keeps going after a failure and records what the screen,
// the page and the threads of the app looked like at that moment.
//   node tools/android/hang-test.mjs <debug.apk> <bench port> <mode> <minutes>
// Modes: fresh     app data cleared before each start (tools are unpacked again)
//        boot      the same, right after a restart of Android
//        download  one start, then downloads while the page asks for the list
//        recreate  Android builds a new window again and again while replies are
//                  on their way (a change of the font size does that)
//        picture   like fresh, judged only by the screen: also for release builds
import { execFileSync } from "node:child_process";
import fs from "node:fs";

const [apk, port, mode, minutes] = process.argv.slice(2);
const PKG = "com.velocity.downloader";
const END = Date.now() + Number(minutes) * 60_000;
const T = { encoding: "utf8", maxBuffer: 1 << 28, timeout: 120_000 };
const adb = (...a) => execFileSync("adb", a, T);
const sh = (c) => adb("shell", c);
const quiet = (f, other = "") => { try { return f(); } catch (e) { return other || `(${e.message.split("\n")[0]})`; } };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const png = () => execFileSync("adb", ["exec-out", "screencap", "-p"], { maxBuffer: 1 << 28, timeout: 60_000 });
const pid = () => quiet(() => sh(`pidof ${PKG}`).trim(), " ").trim();
const limit = (ms, what, p) => { let t; return Promise.race([p, new Promise((_, no) => (t = setTimeout(() => no(new Error(`no answer: ${what}`)), ms)))]).finally(() => clearTimeout(t)); };
process.on("unhandledRejection", (e) => console.log("unhandled:", e?.message));

// ---- the page, over a new debugging connection each time
async function connect() {
  const id = pid();
  if (!id) throw new Error("app is not running");
  adb("forward", "tcp:9333", `localabstract:webview_devtools_remote_${id}`);
  const list = await (await fetch("http://127.0.0.1:9333/json", { signal: AbortSignal.timeout(5000) })).json();
  const t = list.find((t) => t.type === "page" && JSON.parse(t.description || "{}").attached);
  if (!t) throw new Error(`no attached page: ${JSON.stringify(list.map((t) => [t.type, t.url, t.description]))}`);
  const ws = new WebSocket(t.webSocketDebuggerUrl);
  await limit(5000, "connection", new Promise((yes, no) => ((ws.onopen = yes), (ws.onerror = () => no(new Error("connection refused"))))));
  let n = 0;
  const open = new Map();
  ws.onmessage = (m) => { const d = JSON.parse(m.data); open.get(d.id)?.(d); open.delete(d.id); };
  const run = (expression, ms = 5000) => {
    const id = ++n;
    const p = new Promise((yes, no) => open.set(id, (d) => (d.result?.exceptionDetails || d.error ? no(new Error(JSON.stringify(d.error ?? d.result.exceptionDetails.exception?.description))) : yes(d.result.result.value))));
    ws.send(JSON.stringify({ id, method: "Runtime.evaluate", params: { expression, returnByValue: true, awaitPromise: true } }));
    return limit(ms, "debugging connection", p);
  };
  return { run, close: () => ws.close(), url: t.url };
}
const START = (key, cmd, args) => `((window.__h ??= {}).${key} = "waiting", window.__TAURI_INTERNALS__.invoke("velocity", ${JSON.stringify({ cmd, args })}).then((r) => (window.__h.${key} = JSON.stringify(r ?? null)), (e) => (window.__h.${key} = "error " + JSON.stringify(e))), 1)`;
let calls = 0;
/** Ask the app through the page. The page keeps the reply, so a lost debugging answer is told apart from a lost reply. */
async function ask(page, cmd, args = {}, ms = 20_000) {
  const key = `k${++calls}`;
  await page.run(START(key, cmd, args));
  for (const end = Date.now() + ms; Date.now() < end; await sleep(20)) {
    const r = await page.run(`window.__h.${key}`);
    if (r !== "waiting") { await page.run(`delete window.__h.${key}`); return r; }
  }
  throw Object.assign(new Error(`REPLY LOST: ${cmd} (${key})`), { lost: true });
}

// ---- evidence
let found = 0;
async function evidence(why, page) {
  if (++found > 6) return;
  const out = (name, text) => console.log(`---- ${name}\n${String(text).trim().slice(0, 14_000)}`);
  console.log(`\n######## FAILURE ${found}: ${why}  ${new Date().toISOString()}`);
  const p = quiet(png, Buffer.alloc(0));
  fs.writeFileSync(`hang-${found}.png`, p);
  out("screen", `${p.length} bytes`);
  const id = pid();
  out("processes", quiet(() => sh("ps -A -o PID,PPID,S,PCPU,TIME,NAME | grep -E 'PID|velocity|webview'")));
  out("load", quiet(() => sh("uptime; head -3 /proc/meminfo")));
  if (page) {
    out("page: same connection", await page.run("document.readyState + ' ' + document.visibilityState + ' h1=' + document.querySelector('h1')?.textContent").catch((e) => e.message));
  }
  const p2 = await connect().catch((e) => out("new connection", e.message));
  if (p2) {
    out("page: new connection", await p2.run(`JSON.stringify({ url: location.href, state: document.readyState, visible: document.visibilityState, h1: document.querySelector("h1")?.textContent, body: document.body?.innerHTML.length, open: Object.entries(window.__h ?? {}).filter(([, v]) => v === "waiting").map(([k]) => k), requests: performance.getEntriesByType("resource").slice(-6).map((r) => [r.name.slice(0, 90), Math.round(r.startTime), Math.round(r.duration)]), now: Math.round(performance.now()) })`).catch((e) => e.message));
    out("another call now", await ask(p2, "app_info", {}, 8000).catch((e) => e.message));
    out("the list now", (await ask(p2, "list_downloads", {}, 8000).catch((e) => e.message)).slice(0, 200));
  }
  const view = quiet(() => sh("pidof com.google.android.webview:sandboxed_process0:org.chromium.content.app.SandboxedProcessService0:0 || true")).trim();
  out("threads of the app", quiet(() => sh(`debuggerd -b ${id} 2>&1 | grep -E '^"|#0[0-9]|Cmd|sysTid' | cut -c1-190 | head -400`)));
  if (/^\d+$/.test(view)) out("threads of the page process", quiet(() => sh(`debuggerd -b ${view} 2>&1 | grep -E '^"|#0[0-6]' | cut -c1-170 | head -90`)));
  out("log of the app", quiet(() => sh(`logcat -d --pid=${id} | tail -70`)));
  out("system log", quiet(() => sh("logcat -d -b main,system,crash | grep -i -E 'velocity|chromium|webview|ANR|WindowManager|gralloc|renderthread' | tail -45")));
  await sleep(30_000);
  out("screen 30 s later", `${quiet(png, Buffer.alloc(0)).length} bytes`);
  console.log(`######## END ${found}\n`);
}

// ---- runs
const sizes = [];
let n = 0, bad = 0;
const waitBoot = async () => {
  adb("wait-for-device");
  for (const end = Date.now() + 240_000; Date.now() < end; await sleep(1000)) if (quiet(() => sh("getprop sys.boot_completed"), " ").trim() === "1") return;
  throw new Error("Android did not start again");
};
const root = async () => { quiet(() => adb("root")); await sleep(1500); adb("wait-for-device"); };
await waitBoot();
await root();
adb("install", "-r", apk);
const sdk = Number(sh("getprop ro.build.version.sdk"));
const web = quiet(() => sh("dumpsys webviewupdate | grep -i 'current webview'")).trim();
console.log(`mode ${mode}, API ${sdk}, ${web}`);
const grant = () => sdk >= 33 && sh(`pm grant ${PKG} android.permission.POST_NOTIFICATIONS`);

async function freshStart() {
  sh(`am force-stop ${PKG}; pm clear ${PKG}`);
  grant();
  sh("logcat -c; echo 3 > /proc/sys/vm/drop_caches; input keyevent KEYCODE_WAKEUP; wm dismiss-keyguard");
  sh(`am start -W -n ${PKG}/.MainActivity`);
}
if (mode === "download" || mode === "recreate") {
  await freshStart();
  let page;
  for (const end = Date.now() + 60_000; Date.now() < end; await sleep(500)) {
    page = await connect().catch(() => null);
    if (await page?.run("document.querySelector('h1')?.textContent").catch(() => "")) break;
    page?.close();
  }
  const s = JSON.parse(await ask(page, "get_settings"));
  await ask(page, "save_settings", { settings: { ...s, allowPrivateNetwork: true } });
}
let oldPages = 0;
while (Date.now() < END) {
  n++;
  let page;
  try {
    if (mode === "recreate") {
      page = await connect();
      if (n % 40 === 1) await ask(page, "add_download", { url: `http://10.0.2.2:${port}/file/200000000?seed=${n}&pool=r${n}&pool_rate=3000000` });
      await page.run(`(() => { for (let i = 0; i < 60; i++) window.__TAURI_INTERNALS__.invoke("velocity", { cmd: "list_downloads", args: {} }).catch(() => {}); return 1; })()`);
      sh(`settings put system font_scale ${n % 2 ? "1.15" : "1.0"}`);
      page.close();
      page = null;
      let last, title = "";
      for (const end = Date.now() + 25_000; !title && Date.now() < end; await sleep(200))
        try { page ??= await connect(); title = await page.run("document.querySelector('h1')?.textContent ?? ''", 3000); } catch (e) { last = e; page?.close(); page = null; }
      if (!title) throw new Error(`FROZEN after a new window (${last?.message})`);
      const list = await (await fetch("http://127.0.0.1:9333/json", { signal: AbortSignal.timeout(5000) })).json();
      oldPages = Math.max(oldPages, list.filter((t) => t.type === "page").length - 1);
      await sleep(300);
    } else if (mode === "download") {
      page = await connect();
      const add = await ask(page, "add_download", { url: `http://10.0.2.2:${port}/file/60000000?seed=${n}&pool=h${n}&rate=2500000` });
      if (add.startsWith("error")) throw new Error(add);
      for (const end = Date.now() + 90_000; ; await sleep(30)) {
        const list = JSON.parse(await ask(page, "list_downloads"));
        if (list.every((d) => ["completed", "failed", "cancelled"].includes(d.state))) break;
        if (Date.now() > end) throw new Error("download did not end");
      }
    } else {
      if (mode === "boot") { adb("reboot"); await sleep(5000); await waitBoot(); await root(); }
      await freshStart();
      if (mode === "picture") {
        // a finished home screen is a much larger picture than an empty one
        let size = 0;
        for (const end = Date.now() + 40_000; size < 45_000 && Date.now() < end; await sleep(700)) size = png().length;
        sizes.push(size);
        if (size < 45_000) throw new Error(`BLANK SCREEN after 40 s (${size} bytes)`);
      } else {
        let last, title = "";
        for (const end = Date.now() + 40_000; !title && Date.now() < end; await sleep(300))
          try { page ??= await connect(); title = await page.run("document.querySelector('h1')?.textContent ?? ''"); } catch (e) { last = e; page?.close(); page = null; }
        if (!title) throw new Error(`PAGE GIVES NO ANSWER after 40 s (${last?.message})`);
        sizes.push(png().length);
        // while the tools are unpacked
        for (let i = 0; i < 150; i++) await ask(page, i % 3 ? "list_downloads" : "stats");
      }
    }
  } catch (e) {
    bad++;
    console.log(`${n}: ${e.message}`);
    await evidence(e.message, page).catch((e2) => console.log("evidence:", e2.message));
    if (mode === "recreate") {
      await freshStart().catch(() => {});
      await sleep(15_000);
    }
  }
  quiet(() => page?.close());
  if (n % 10 === 0) console.log(`${n} runs, ${bad} failed, ${calls} calls`);
}
sizes.sort((a, b) => a - b);
console.log(`RESULT mode ${mode} API ${sdk}: ${n} runs, ${bad} failed, ${calls} calls; picture ${sizes[0]} to ${sizes.at(-1)} bytes; most old pages at once ${oldPages}`);
process.exit(0);
