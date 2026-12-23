import * as RSwitch from "@radix-ui/react-switch";
import * as RTooltip from "@radix-ui/react-tooltip";
import * as RDialog from "@radix-ui/react-dialog";
import { X } from "lucide-react";
import { forwardRef, type ButtonHTMLAttributes, type InputHTMLAttributes, type ReactNode, type SelectHTMLAttributes } from "react";
import { cn } from "@/lib/format";

type Variant = "primary" | "secondary" | "ghost" | "danger";
type Size = "sm" | "md" | "icon";

const variants: Record<Variant, string> = {
  primary:
    "accent-gradient text-white shadow-[0_6px_20px_-8px_rgba(77,141,255,0.7)] hover:brightness-110 active:brightness-95 disabled:opacity-50",
  secondary: "bg-ink-750 text-ink-100 border border-ink-600 hover:bg-ink-700 hover:border-ink-500 disabled:opacity-50",
  ghost: "text-ink-300 hover:text-ink-100 hover:bg-ink-750 disabled:opacity-40",
  danger: "bg-bad-500/10 text-bad-500 border border-bad-500/30 hover:bg-bad-500/20 disabled:opacity-50",
};
const sizes: Record<Size, string> = {
  sm: "h-8 px-3 text-[13px] gap-1.5 rounded-lg",
  md: "h-10 px-4 text-sm gap-2 rounded-[10px]",
  icon: "h-10 w-10 md:h-8 md:w-8 rounded-lg justify-center",
};

export const Button = forwardRef<HTMLButtonElement, ButtonHTMLAttributes<HTMLButtonElement> & { variant?: Variant; size?: Size }>(
  ({ variant = "secondary", size = "md", className, ...p }, ref) => (
    <button
      ref={ref}
      className={cn("inline-flex items-center font-medium transition-[background,filter,border-color,color] duration-150 disabled:cursor-not-allowed shrink-0", variants[variant], sizes[size], className)}
      {...p}
    />
  ),
);
Button.displayName = "Button";

export function IconButton({ label, children, className, ...p }: ButtonHTMLAttributes<HTMLButtonElement> & { label: string; children: ReactNode }) {
  return (
    <Tip text={label}>
      <Button variant="ghost" size="icon" aria-label={label} className={className} {...p}>
        {children}
      </Button>
    </Tip>
  );
}

export const Input = forwardRef<HTMLInputElement, InputHTMLAttributes<HTMLInputElement>>(({ className, ...p }, ref) => (
  <input
    ref={ref}
    className={cn(
      "h-10 w-full rounded-[10px] bg-ink-850 border border-ink-600 px-3 text-sm text-ink-100 placeholder:text-ink-400 outline-none focus:border-volt-500 focus:ring-2 focus:ring-volt-500/20 transition",
      className,
    )}
    {...p}
  />
));
Input.displayName = "Input";

export const Select = forwardRef<HTMLSelectElement, SelectHTMLAttributes<HTMLSelectElement>>(({ className, ...p }, ref) => (
  <select
    ref={ref}
    className={cn("h-10 rounded-[10px] bg-ink-850 border border-ink-600 px-3 text-sm text-ink-100 outline-none focus:border-volt-500", className)}
    {...p}
  />
));
Select.displayName = "Select";

export function Panel({ className, children, ...p }: React.HTMLAttributes<HTMLDivElement>) {
  return (
    <div className={cn("panel", className)} {...p}>
      {children}
    </div>
  );
}

export function SectionTitle({ children, action }: { children: ReactNode; action?: ReactNode }) {
  return (
    <div className="flex items-center justify-between mb-3">
      <h2 className="text-[13px] font-semibold uppercase tracking-[0.08em] text-ink-300">{children}</h2>
      {action}
    </div>
  );
}

const badgeTone: Record<string, string> = {
  downloading: "bg-volt-500/12 text-volt-300 border-volt-500/30",
  inspecting: "bg-volt-500/12 text-volt-300 border-volt-500/30",
  processing: "bg-iris-500/12 text-iris-400 border-iris-500/30",
  verifying: "bg-iris-500/12 text-iris-400 border-iris-500/30",
  queued: "bg-ink-700 text-ink-200 border-ink-500",
  paused: "bg-warn-500/10 text-warn-500 border-warn-500/30",
  completed: "bg-ok-500/10 text-ok-500 border-ok-500/30",
  failed: "bg-bad-500/10 text-bad-500 border-bad-500/30",
  cancelled: "bg-ink-750 text-ink-400 border-ink-600",
};

export function StateBadge({ state }: { state: string }) {
  return (
    <span className={cn("inline-flex items-center gap-1.5 h-[22px] px-2 rounded-md border text-[11px] font-semibold uppercase tracking-wide", badgeTone[state] ?? badgeTone.queued)}>
      {(state === "downloading" || state === "processing") && <span className="h-1.5 w-1.5 rounded-full bg-current animate-pulse" />}
      {state}
    </span>
  );
}

export function ProgressBar({ pct, live, className }: { pct: number | null; live?: boolean; className?: string }) {
  return (
    <div className={cn("h-1.5 w-full rounded-full bg-ink-700 overflow-hidden", className)} role="progressbar" aria-valuenow={pct ?? undefined} aria-valuemin={0} aria-valuemax={100}>
      {pct == null ? (
        <div className="h-full w-1/3 rounded-full accent-gradient opacity-70 animate-[pulse_1.4s_ease-in-out_infinite]" />
      ) : (
        <div className={cn("h-full rounded-full transition-[width] duration-300 ease-out", live ? "progress-live" : "accent-gradient")} style={{ width: `${Math.max(pct, 0.5)}%` }} />
      )}
    </div>
  );
}

export function Switch({ checked, onChange, label, id }: { checked: boolean; onChange: (v: boolean) => void; label: string; id?: string }) {
  return (
    <RSwitch.Root
      id={id}
      checked={checked}
      onCheckedChange={onChange}
      aria-label={label}
      className="relative h-[22px] w-[38px] shrink-0 rounded-full bg-ink-600 data-[state=checked]:bg-volt-500 transition-colors"
    >
      <RSwitch.Thumb className="block h-[18px] w-[18px] rounded-full bg-white shadow translate-x-[2px] data-[state=checked]:translate-x-[18px] transition-transform" />
    </RSwitch.Root>
  );
}

export function Tip({ text, children }: { text: string; children: ReactNode }) {
  return (
    <RTooltip.Root delayDuration={350}>
      <RTooltip.Trigger asChild>{children}</RTooltip.Trigger>
      <RTooltip.Portal>
        <RTooltip.Content sideOffset={6} className="z-50 rounded-md bg-ink-950 border border-ink-600 px-2 py-1 text-xs text-ink-100 shadow-lg">
          {text}
        </RTooltip.Content>
      </RTooltip.Portal>
    </RTooltip.Root>
  );
}

export function Modal({ open, onOpenChange, title, children, footer }: { open: boolean; onOpenChange: (o: boolean) => void; title: string; children: ReactNode; footer?: ReactNode }) {
  return (
    <RDialog.Root open={open} onOpenChange={onOpenChange}>
      <RDialog.Portal>
        <RDialog.Overlay className="fixed inset-0 z-40 bg-black/60 backdrop-blur-[2px]" />
        <RDialog.Content className="fixed z-50 left-1/2 top-1/2 -translate-x-1/2 -translate-y-1/2 w-[min(520px,92vw)] panel p-5 shadow-2xl">
          <div className="flex items-center justify-between mb-4">
            <RDialog.Title className="text-base font-semibold">{title}</RDialog.Title>
            <RDialog.Close asChild>
              <Button variant="ghost" size="icon" aria-label="Close">
                <X size={16} />
              </Button>
            </RDialog.Close>
          </div>
          <RDialog.Description asChild>
            <div className="text-sm text-ink-200">{children}</div>
          </RDialog.Description>
          {footer && <div className="mt-5 flex flex-wrap justify-end gap-2">{footer}</div>}
        </RDialog.Content>
      </RDialog.Portal>
    </RDialog.Root>
  );
}

export function Empty({ icon, title, body, action }: { icon: ReactNode; title: string; body?: string; action?: ReactNode }) {
  return (
    <div className="flex flex-col items-center justify-center text-center py-16 px-6">
      <div className="h-12 w-12 rounded-2xl bg-ink-750 border border-ink-600 grid place-items-center text-ink-300 mb-4">{icon}</div>
      <p className="font-medium text-ink-100">{title}</p>
      {body && <p className="text-sm text-ink-300 mt-1 max-w-sm">{body}</p>}
      {action && <div className="mt-5">{action}</div>}
    </div>
  );
}

export function Field({ label, hint, children, htmlFor }: { label: string; hint?: string; children: ReactNode; htmlFor?: string }) {
  return (
    <div className="flex flex-wrap md:flex-nowrap items-start justify-between gap-x-4 md:gap-x-6 gap-y-3 py-4 border-b border-ink-700/70 last:border-0">
      <div className="min-w-0 flex-1 basis-[52%] md:basis-auto">
        <label htmlFor={htmlFor} className="text-sm font-medium text-ink-100">
          {label}
        </label>
        {hint && <p className="text-xs text-ink-300 mt-0.5 max-w-md leading-relaxed">{hint}</p>}
      </div>
      <div className="shrink-0 flex items-center gap-2">{children}</div>
    </div>
  );
}
