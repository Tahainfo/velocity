import type { QualityPreset } from "@/lib/schemas";

export const PRESET_LABEL: Record<QualityPreset, string> = {
  best: "Best available",
  p2160: "2160p",
  p1440: "1440p",
  p1080: "1080p",
  p720: "720p",
  p480: "480p",
  audio_only: "Audio only",
};
