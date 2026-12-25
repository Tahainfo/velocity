import type { ReactNode } from "react";
import { cn } from "@/lib/format";

export function PageHeader({ title, sub, actions, sticky }: { title: string; sub?: string; actions?: ReactNode; sticky?: boolean }) {
  return (
    <header className={cn("mb-6 flex flex-wrap items-center justify-between gap-x-6 gap-y-3", sticky && "sticky top-0 z-10 -mx-4 -mt-3 bg-bg px-4 py-3 md:mx-0 md:px-0")}>
      <div className="min-w-0">
        <h1 className="wide text-xl font-semibold leading-tight">{title}</h1>
        {sub && <p className="mt-1 max-w-[65ch] text-muted">{sub}</p>}
      </div>
      {actions && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
    </header>
  );
}
