import * as RSwitch from "@radix-ui/react-switch";
import * as RTooltip from "@radix-ui/react-tooltip";
import * as RDialog from "@radix-ui/react-dialog";
import { X } from "lucide-react";
import { forwardRef, type ButtonHTMLAttributes, type InputHTMLAttributes, type ReactNode, type SelectHTMLAttributes } from "react";
import { cn } from "@/lib/format";

type Variant = "primary" | "secondary" | "ghost" | "danger";
type Size = "sm" | "md" | "icon";

const variants: Record<Variant, string> = {
  primary: "bg-brand text-on-brand font-semibold hover:bg-brand-hover",
  secondary: "border border-line-strong text-fg hover:bg-raised",
  ghost: "text-muted hover:bg-raised hover:text-fg",
  danger: "bg-bad-soft text-bad border border-bad hover:bg-raised",
};
/** Phones get targets of 44 px. */
const sizes: Record<Size, string> = {
  sm: "h-11 px-3.5 gap-2 rounded-md md:h-9 md:px-3",
  md: "h-12 px-5 gap-2 rounded-lg md:h-11",
  icon: "h-11 w-11 rounded-md justify-center md:h-9 md:w-9",
};

export const Button = forwardRef<HTMLButtonElement, ButtonHTMLAttributes<HTMLButtonElement> & { variant?: Variant; size?: Size }>(
  ({ variant = "secondary", size = "md", className, ...p }, ref) => (
    <button
      ref={ref}
      className={cn(
        "inline-flex shrink-0 items-center whitespace-nowrap font-medium transition-colors duration-150 active:translate-y-px disabled:pointer-events-none disabled:border disabled:border-line disabled:bg-transparent disabled:text-quiet",
        variants[variant],
        sizes[size],
        className,
      )}
      {...p}
    />
  ),
);
Button.displayName = "Button";

export function IconButton({ label, children, className, ...p }: ButtonHTMLAttributes<HTMLButtonElement> & { label: string; children: ReactNode }) {
  return (
    <Tip text={label}>
      <Button variant="ghost" size="icon" aria-label={label} className={cn("disabled:border-transparent", className)} {...p}>
        {children}
      </Button>
    </Tip>
  );
}

const field =
  "rounded-lg border border-line-strong bg-field px-3.5 text-base text-fg placeholder:text-quiet outline-none transition-colors focus:border-brand focus:ring-2 focus:ring-brand/40 md:text-sm";

export const Input = forwardRef<HTMLInputElement, InputHTMLAttributes<HTMLInputElement>>(({ className, ...p }, ref) => (
  <input ref={ref} className={cn("h-11 w-full min-w-0", field, className)} {...p} />
));
Input.displayName = "Input";

export const Select = forwardRef<HTMLSelectElement, SelectHTMLAttributes<HTMLSelectElement>>(({ className, ...p }, ref) => (
  <select ref={ref} className={cn("h-11", field, "disabled:text-quiet", className)} {...p} />
));
Select.displayName = "Select";

export function Checkbox({ className, ...p }: InputHTMLAttributes<HTMLInputElement>) {
  return <input type="checkbox" className={cn("size-5 shrink-0 accent-brand md:size-4", className)} {...p} />;
}

export function SectionTitle({ children, action }: { children: ReactNode; action?: ReactNode }) {
  return (
    <div className="mb-2 flex min-h-9 items-center justify-between gap-4">
      <h2 className="text-base font-semibold">{children}</h2>
      {action}
    </div>
  );
}

/** One figure with its name, for a row of figures separated by thin lines. */
export function Figure({ label, value, sub }: { label: string; value: ReactNode; sub?: ReactNode }) {
  return (
    <div className="min-w-0">
      <dt className="text-xs text-muted">{label}</dt>
      <dd className="num wide mt-0.5 whitespace-nowrap text-lg font-semibold">{value}</dd>
      {sub && <dd className="num text-xs text-quiet">{sub}</dd>}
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
      className="relative my-1 h-7 w-12 shrink-0 rounded-full border border-line-strong bg-track transition-colors data-[state=checked]:border-brand data-[state=checked]:bg-brand"
    >
      <RSwitch.Thumb className="block size-5 translate-x-[3px] rounded-full bg-fg transition-transform data-[state=checked]:translate-x-[23px] data-[state=checked]:bg-on-brand" />
    </RSwitch.Root>
  );
}

export function Tip({ text, children }: { text: string; children: ReactNode }) {
  return (
    <RTooltip.Root delayDuration={350}>
      <RTooltip.Trigger asChild>{children}</RTooltip.Trigger>
      <RTooltip.Portal>
        <RTooltip.Content sideOffset={6} className="z-50 rounded-md bg-fg px-2 py-1 text-xs font-medium text-bg">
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
        <RDialog.Overlay className="fixed inset-0 z-40 bg-shade" />
        <RDialog.Content className="sheet-in fixed inset-x-0 bottom-0 z-50 rounded-t-2xl border-t border-line bg-surface p-5 shadow-overlay md:inset-x-auto md:bottom-auto md:left-1/2 md:top-1/3 md:w-[460px] md:-translate-x-1/2 md:rounded-xl md:border">
          <div className="mb-2 flex items-center justify-between">
            <RDialog.Title className="text-lg font-semibold">{title}</RDialog.Title>
            <RDialog.Close asChild>
              <Button variant="ghost" size="icon" aria-label="Close" className="-mr-2">
                <X size={18} />
              </Button>
            </RDialog.Close>
          </div>
          <RDialog.Description asChild>
            <div className="break-words text-muted">{children}</div>
          </RDialog.Description>
          {footer && <div className="mt-6 flex flex-wrap justify-end gap-2 [&>*]:flex-1 [&>*]:justify-center md:[&>*]:flex-none">{footer}</div>}
        </RDialog.Content>
      </RDialog.Portal>
    </RDialog.Root>
  );
}

export function Empty({ title, body, action }: { title: string; body?: string; action?: ReactNode }) {
  return (
    <div className="border-t border-line py-12 md:py-16">
      <p className="text-lg font-semibold">{title}</p>
      {body && <p className="mt-1 max-w-[52ch] text-muted">{body}</p>}
      {action && <div className="mt-5">{action}</div>}
    </div>
  );
}

export function Field({ label, hint, children, htmlFor, stack }: { label: string; hint?: string; children: ReactNode; htmlFor?: string; stack?: boolean }) {
  return (
    <div className={cn("flex items-start justify-between gap-x-6 gap-y-2 border-t border-line py-4", stack && "flex-col md:flex-row")}>
      <div className="min-w-0 flex-1">
        <label htmlFor={htmlFor} className="font-medium">
          {label}
        </label>
        {hint && <p className="mt-0.5 max-w-[52ch] text-xs leading-relaxed text-muted">{hint}</p>}
      </div>
      <div className={cn("flex shrink-0 items-center gap-2", stack && "w-full md:w-auto")}>{children}</div>
    </div>
  );
}
