import { useId, useState } from "react";

export interface Point {
  /** time in ms, if known */
  t?: number;
  v: number;
}

/** Round up to 1, 2, 2.5 or 5 times a power of ten, so that the scale rarely changes. */
function ceiling(v: number) {
  if (v <= 0) return 1;
  const p = 10 ** Math.floor(Math.log10(v));
  return p * ([1, 2, 2.5, 5, 10].find((m) => m * p >= v) ?? 10);
}

/** Line of real samples from the engine; hover or touch reads one value. */
export function Chart({ points, height, unit, name, digits = 0, scale = true }: { points: Point[]; height: number; unit: string; name: string; digits?: number; scale?: boolean }) {
  const id = useId();
  const [at, setAt] = useState<number | null>(null);
  const highest = Math.max(...points.map((p) => p.v), 0);
  const top = ceiling(highest);
  const last = Math.max(points.length - 1, 1);
  const x = (i: number) => (i / last) * 100;
  const y = (v: number) => 100 - (v / top) * 100;
  const line = points.map((p, i) => `${x(i).toFixed(2)},${y(p.v).toFixed(2)}`).join(" ");
  const read = at != null ? points[Math.min(at, points.length - 1)] : undefined;
  const text = (v: number) => `${v.toFixed(v > 0 && v < 10 ? Math.max(digits, 1) : digits)}${unit && ` ${unit}`}`;
  const now = points[points.length - 1]?.v ?? 0;

  return (
    <div
      className="relative touch-pan-y"
      style={{ height }}
      onPointerMove={(e) => {
        const r = e.currentTarget.getBoundingClientRect();
        setAt(Math.max(0, Math.min(last, Math.round(((e.clientX - r.left) / r.width) * last))));
      }}
      onPointerLeave={() => setAt(null)}
    >
      {scale && highest > 0 && (
        <div className="num pointer-events-none absolute inset-0 text-xs text-quiet" aria-hidden>
          {[top, top / 2].map((v) => (
            <div key={v} className="absolute inset-x-0 border-t border-line" style={{ top: `${y(v)}%` }}>
              <span className="absolute right-0 top-1 bg-bg pl-2">{text(v)}</span>
            </div>
          ))}
        </div>
      )}
      <svg viewBox="0 0 100 100" preserveAspectRatio="none" className="relative h-full w-full overflow-visible text-brand" role="img" aria-labelledby={id}>
        <title id={id}>{`${name}: ${text(now)} now, scale up to ${text(top)}`}</title>
        <polygon points={`0,100 ${line} 100,100`} fill="currentColor" opacity={0.14} />
        <polyline points={line} fill="none" stroke="currentColor" strokeWidth={2} strokeLinejoin="round" vectorEffect="non-scaling-stroke" />
      </svg>
      <div className="absolute inset-x-0 bottom-0 border-t border-line-strong" />
      {read && at != null && (
        <div className="pointer-events-none absolute inset-y-0 border-l border-line-strong" style={{ left: `${x(at)}%` }}>
          <div className={`num absolute top-0 whitespace-nowrap rounded-md bg-fg px-2 py-1 text-xs font-medium text-bg ${x(at) > 50 ? "right-2" : "left-2"}`}>
            {text(read.v)}
            {read.t != null && <span className="ml-2 font-normal">{new Date(read.t).toLocaleTimeString()}</span>}
          </div>
        </div>
      )}
    </div>
  );
}
