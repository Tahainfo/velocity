import { useMemo } from "react";
import { AudioLines, Check } from "lucide-react";
import { bytes, cn } from "@/lib/format";
import type { MediaFormat, QualityPreset } from "@/lib/schemas";
import { PRESET_LABEL } from "./presets";

export type Choice = { kind: "preset"; preset: QualityPreset } | { kind: "format"; format: MediaFormat };

/** The qualities this video really has, as one list with a single choice. */
export function QualityChoice({ presets, choice, onChoose }: { presets: QualityPreset[]; choice: Choice; onChoose: (c: Choice) => void }) {
  const chosen = choice.kind === "preset" ? choice.preset : null;
  return (
    <div
      className="grid grid-cols-2 gap-2"
      role="radiogroup"
      aria-label="Quality preset"
      onKeyDown={(e) => {
        const step = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[e.key];
        if (!step) return;
        e.preventDefault();
        const from = Math.max(0, presets.indexOf(chosen ?? presets[0]!));
        const to = (from + step + presets.length) % presets.length;
        onChoose({ kind: "preset", preset: presets[to]! });
        (e.currentTarget.children[to] as HTMLElement | undefined)?.focus();
      }}
    >
      {presets.map((p, i) => {
        const on = chosen === p;
        return (
          <button
            key={p}
            role="radio"
            aria-checked={on}
            tabIndex={on || (chosen == null && i === 0) ? 0 : -1}
            onClick={() => onChoose({ kind: "preset", preset: p })}
            className={cn(
              "flex h-12 items-center justify-between gap-2 rounded-lg border px-4 text-left text-base font-medium transition-colors",
              on ? "border-brand bg-brand-soft" : "border-line-strong hover:bg-surface",
            )}
          >
            {PRESET_LABEL[p]}
            {on ? <Check size={18} className="text-brand" aria-hidden /> : p === "audio_only" && <AudioLines size={18} className="text-muted" aria-hidden />}
          </button>
        );
      })}
    </div>
  );
}

function codec(c: string | null) {
  if (!c || c === "none") return null;
  return c.split(".")[0];
}

export function FormatTable({ formats, choice, onChoose }: { formats: MediaFormat[]; choice: Choice; onChoose: (c: Choice) => void }) {
  const rows = useMemo(
    () => formats.filter((f) => f.hasVideo || f.hasAudio).sort((a, b) => (b.height ?? 0) - (a.height ?? 0) || (b.tbr ?? 0) - (a.tbr ?? 0)),
    [formats],
  );
  return (
    <table className="num w-full text-left">
      <thead className="text-xs text-muted">
        <tr>
          <th scope="col" className="w-9 py-2">
            <span className="sr-only">Choose</span>
          </th>
          <th scope="col" className="py-2 font-medium">Resolution</th>
          <th scope="col" className="py-2 font-medium">Codecs</th>
          <th scope="col" className="py-2 font-medium max-md:hidden">File type</th>
          <th scope="col" className="py-2 font-medium max-md:hidden">ID</th>
          <th scope="col" className="py-2 text-right font-medium">Size</th>
        </tr>
      </thead>
      <tbody>
        {rows.map((f) => {
          const on = choice.kind === "format" && choice.format.formatId === f.formatId;
          const resolution = !f.hasVideo ? "Audio" : f.height ? `${f.height}p${f.fps && f.fps > 30 ? Math.round(f.fps) : ""}` : "Video";
          return (
            <tr key={f.formatId} onClick={() => onChoose({ kind: "format", format: f })} className={cn("h-11 cursor-pointer border-t border-line md:h-10", on ? "bg-brand-soft" : "hover:bg-surface")}>
              <td className="pl-2">
                <input type="radio" name="format" className="size-5 accent-brand align-middle md:size-4" checked={on} onChange={() => onChoose({ kind: "format", format: f })} aria-label={`${resolution}, format ${f.formatId}`} />
              </td>
              <td className="font-medium">{resolution}</td>
              <td className="text-muted">{[codec(f.vcodec), codec(f.acodec)].filter(Boolean).join(" + ") || "—"}</td>
              <td className="text-muted max-md:hidden">{f.ext ?? "—"}</td>
              <td className="text-muted max-md:hidden">{f.formatId}</td>
              <td className="pr-2 text-right text-muted">{f.filesize ? bytes(f.filesize) : "—"}</td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}
