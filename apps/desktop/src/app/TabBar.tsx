import { useEffect, useState } from "react";
import { Menu } from "lucide-react";
import { cn } from "@/lib/format";
import { useUi, type Route } from "@/stores/ui";
import { MAIN, TOOLS, useRunningCount } from "./nav";

const TABS: Route[] = ["dashboard", "downloads", "extractor", "history"];
const ALL = [...MAIN, ...TOOLS];

/** Phone navigation: four main screens, the rest behind "More". */
export function TabBar() {
  const { route, go } = useUi();
  const [more, setMore] = useState(false);
  const running = useRunningCount();

  useEffect(() => {
    if (!more) return;
    const close = (e: KeyboardEvent) => e.key === "Escape" && setMore(false);
    window.addEventListener("keydown", close);
    return () => window.removeEventListener("keydown", close);
  }, [more]);

  const open = (id: Route) => {
    setMore(false);
    go(id);
  };
  const tab = (on: boolean) => cn("flex h-16 flex-1 flex-col items-center justify-center gap-1 text-xs", on ? "font-semibold text-fg" : "text-muted");
  const pill = (on: boolean) => cn("relative grid h-7 w-14 place-items-center rounded-full transition-colors", on && "bg-brand-soft text-brand");

  return (
    <nav className="relative z-30 shrink-0 border-t border-line bg-surface md:hidden" aria-label="Tabs">
      {more && (
        <>
          <button className="fixed inset-0 -z-10 bg-shade" aria-label="Close menu" onClick={() => setMore(false)} />
          <div className="sheet-in absolute inset-x-0 bottom-full rounded-t-2xl border-t border-line bg-surface p-2">
            {ALL.filter((n) => !TABS.includes(n.id)).map(({ id, label, icon: Icon }) => (
              <button
                key={id}
                onClick={() => open(id)}
                aria-current={route === id ? "page" : undefined}
                className={cn("flex h-13 w-full items-center gap-4 rounded-lg px-4 text-left text-base", route === id && "bg-brand-soft font-semibold")}
              >
                <Icon size={20} className={route === id ? "text-brand" : "text-muted"} aria-hidden />
                {label}
              </button>
            ))}
          </div>
        </>
      )}
      <div className="flex bg-surface px-1">
        {ALL.filter((n) => TABS.includes(n.id)).map(({ id, label, icon: Icon }) => (
          <button key={id} onClick={() => open(id)} aria-current={route === id ? "page" : undefined} className={tab(route === id)}>
            <span className={pill(route === id)}>
              <Icon size={20} aria-hidden />
              {id === "downloads" && running > 0 && <span className="num absolute -top-1 left-8 min-w-5 rounded-full bg-brand px-1 text-center text-xs font-bold leading-5 text-on-brand">{running}</span>}
            </span>
            {id === "dashboard" ? "Home" : label}
          </button>
        ))}
        <button onClick={() => setMore((m) => !m)} aria-expanded={more} className={tab(more || !TABS.includes(route))}>
          <span className={pill(more || !TABS.includes(route))}>
            <Menu size={20} aria-hidden />
          </span>
          More
        </button>
      </div>
    </nav>
  );
}
