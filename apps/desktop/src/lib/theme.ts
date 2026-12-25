import { useEffect } from "react";
import { setWindowTheme } from "@/lib/ipc";

const KEY = "velocity.theme";
const systemLight = window.matchMedia("(prefers-color-scheme: light)");

/** "dark" (default), "light" or "system". public/theme.js does the same before the first paint. */
function apply(theme: string) {
  const light = theme === "light" || (theme === "system" && systemLight.matches);
  document.documentElement.classList.toggle("light", light);
  try {
    localStorage.setItem(KEY, theme);
  } catch {
    // only costs a short flash at the next start
  }
  void setWindowTheme(theme, light);
}

export function useTheme(theme: string | undefined) {
  useEffect(() => {
    if (!theme) return;
    const update = () => apply(theme);
    update();
    systemLight.addEventListener("change", update);
    return () => systemLight.removeEventListener("change", update);
  }, [theme]);
}
