import { AlertTriangle, CheckCircle2, Info, X } from "lucide-react";
import { useUi } from "@/stores/ui";

const LOOK = { success: [CheckCircle2, "text-ok"], error: [AlertTriangle, "text-bad"], info: [Info, "text-brand"] } as const;

export function Toasts() {
  const { toasts, dismiss } = useUi();
  return (
    <div className="fixed inset-x-3 bottom-20 z-50 flex flex-col gap-2 md:inset-x-auto md:bottom-5 md:right-5 md:w-[360px]" aria-live="polite">
      {toasts.map((t) => {
        const [Icon, tone] = LOOK[t.kind];
        return (
          <div key={t.id} className="toast-in flex gap-3 rounded-lg border border-line bg-field py-3 pl-4 pr-1 shadow-overlay" role={t.kind === "error" ? "alert" : "status"}>
            <Icon size={18} className={`mt-px shrink-0 ${tone}`} aria-hidden />
            <div className="min-w-0 flex-1">
              <p className="font-semibold">{t.title}</p>
              {t.body && <p className="mt-0.5 line-clamp-3 break-words text-xs text-muted">{t.body}</p>}
            </div>
            <button onClick={() => dismiss(t.id)} className="-my-2 grid size-11 shrink-0 place-items-center rounded-md text-muted hover:text-fg" aria-label="Dismiss">
              <X size={16} />
            </button>
          </div>
        );
      })}
    </div>
  );
}
