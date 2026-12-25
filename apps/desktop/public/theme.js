// Applies the last used theme before the first paint. See src/lib/theme.ts.
(function () {
  var t = null;
  try { t = localStorage.getItem("velocity.theme"); } catch (e) { /* no storage: dark */ }
  var light = t === "light" || (t === "system" && window.matchMedia("(prefers-color-scheme: light)").matches);
  document.documentElement.classList.toggle("light", light);
})();
