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
  window.addEventListener("error", function (e) { show((e.message || "error") + (e.filename ? "\n  at " + e.filename + ":" + e.lineno + ":" + e.colno : "") + (e.error && e.error.stack ? "\n" + e.error.stack : "")); });
  window.addEventListener("unhandledrejection", function (e) { show("Unhandled rejection: " + (e.reason && (e.reason.stack || e.reason.message) || String(e.reason))); });
})();
