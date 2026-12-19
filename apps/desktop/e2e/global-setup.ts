import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

export default function globalSetup() {
  const run = process.env.VELOCITY_E2E_DIR!;
  const st = path.join(run, "static");
  fs.mkdirSync(st, { recursive: true });
  fs.mkdirSync(path.join(run, "downloads"), { recursive: true });
  // a real 3 s H.264/AAC clip for the extractor flow
  execFileSync("ffmpeg", ["-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=640x360:rate=25:duration=3", "-f", "lavfi", "-i", "sine=frequency=440:duration=3", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", path.join(st, "clip.mp4")]);
}
