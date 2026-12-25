import { AlertTriangle, ArrowDown, Ban, Check, Clock, Merge, Pause, Search, ShieldCheck, type LucideIcon } from "lucide-react";
import { cn } from "@/lib/format";

const LOOK: Record<string, [LucideIcon, string]> = {
  downloading: [ArrowDown, "text-brand"],
  inspecting: [Search, "text-brand"],
  processing: [Merge, "text-brand"],
  verifying: [ShieldCheck, "text-brand"],
  queued: [Clock, "text-muted"],
  paused: [Pause, "text-warn"],
  completed: [Check, "text-ok"],
  failed: [AlertTriangle, "text-bad"],
  cancelled: [Ban, "text-muted"],
};

export function StatusText({ state, iconOnPhone }: { state: string; iconOnPhone?: boolean }) {
  const [Icon, tone] = LOOK[state] ?? LOOK.queued!;
  return (
    <span className={cn("inline-flex items-center gap-1.5 whitespace-nowrap font-medium", tone)}>
      <Icon size={14} strokeWidth={2.5} aria-hidden />
      <span className={cn("inline-block first-letter:uppercase", iconOnPhone && "max-md:sr-only")}>{state}</span>
    </span>
  );
}

export function ProgressBar({ pct, moving, label }: { pct: number | null; moving?: boolean; label: string }) {
  return (
    <div className="h-1.5 w-full overflow-hidden rounded-full bg-track" role="progressbar" aria-label={label} aria-valuenow={pct == null ? undefined : Math.round(pct)} aria-valuemin={0} aria-valuemax={100}>
      {pct == null ? (
        <div className="bar-unknown h-full w-1/3 rounded-full bg-brand" />
      ) : (
        <div className={cn("h-full rounded-full transition-[width] duration-300 ease-linear", moving ? "bg-brand" : "bg-line-strong")} style={{ width: `${pct}%` }} />
      )}
    </div>
  );
}

const MAX_LANES = 12;

/** One lane per connection the engine wants; the lit ones are moving data right now. */
export function Lanes({ active, target }: { active: number; target: number }) {
  const lanes = Math.max(active, target);
  return (
    <span role="img" aria-label={`${active} of ${target} connections active`} title={`${active} of ${target} connections active`} className="inline-flex items-center gap-[2px]">
      {Array.from({ length: Math.min(lanes, MAX_LANES) }, (_, i) => (
        <span key={i} className={cn("h-3 w-[3px] rounded-[1px]", i < active ? "bg-brand" : "bg-line-strong")} />
      ))}
      {lanes > MAX_LANES && <span className="ml-1">{active}</span>}
    </span>
  );
}
