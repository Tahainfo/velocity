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
  // yt-dlp reads a podcast feed as a playlist, without internet access
  const items = ["First part", "Second part", "Third part"].map((t, i) => `<item><title>${t}</title><link>http://127.0.0.1:18090/static/part${i + 1}.mp4</link></item>`);
  for (const n of [1, 2, 3]) fs.copyFileSync(path.join(st, "clip.mp4"), path.join(st, `part${n}.mp4`));
  fs.writeFileSync(path.join(st, "feed.xml"), `<?xml version="1.0"?><rss version="2.0"><channel><title>Test show</title>${items.join("")}</channel></rss>`);
  fs.writeFileSync(path.join(st, "page.html"), "<!doctype html><title>Page</title><p>No video here</p>");
}
