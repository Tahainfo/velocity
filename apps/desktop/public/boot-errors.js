// Shows startup errors instead of a blank window. Loaded before the app
// bundle as a separate file so it works under the strict CSP.
(function () {
  function show(msg) {
    if (document.getElementById("root") && document.getElementById("root").childElementCount > 0) return;
    var pre = document.getElementById("boot-error") || document.createElement("pre");
    pre.id = "boot-error";
    pre.style.cssText = "margin:24px;padding:16px;white-space:pre-wrap;font:13px monospace;color:#fca5a5;background:#1a0f12;border:1px solid #7f1d1d;border-radius:10px";
    pre.textContent = (pre.textContent ? pre.textContent + "\n\n" : "VELOCITY failed to start:\n\n") + msg;
    document.body.appendChild(pre);
  }
  // The interface needs a web engine from 2023 or later. Windows and most phones keep theirs up to date.
  if (!(window.CSS && CSS.supports && CSS.supports("color", "color-mix(in srgb, red, blue)"))) {
    show(/Android/.test(navigator.userAgent)
      ? "This phone's web engine is too old. Update \"Android System WebView\" and \"Google Chrome\" in the Play Store, then open VELOCITY again."
      : "The web engine (WebView2) is too old. Update Microsoft Edge WebView2, then open VELOCITY again.");
  }
  window.addEventListener("error", function (e) { show((e.message || "error") + (e.filename ? "\n  at " + e.filename + ":" + e.lineno + ":" + e.colno : "") + (e.error && e.error.stack ? "\n" + e.error.stack : "")); });
  window.addEventListener("unhandledrejection", function (e) { show("Unhandled rejection: " + (e.reason && (e.reason.stack || e.reason.message) || String(e.reason))); });
})();
