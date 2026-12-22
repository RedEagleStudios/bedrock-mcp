import { execFileSync } from "node:child_process";
import { join } from "node:path";
import type { Samples, compare } from "./compare.js";

export function probe(path: string) {
  const streams = JSON.parse(
    execFileSync(
      "ffprobe",
      ["-v", "error", "-show_streams", "-of", "json", path],
      { encoding: "utf8", timeout: 20000 },
    ),
  ).streams as {
    codec_type: string;
    width: number;
    height: number;
    duration: string;
  }[];
  if (!streams.some((s) => s.codec_type === "audio"))
    throw Error("Missing game audio");
  const video = streams.find((s) => s.codec_type === "video");
  if (
    video?.width !== 1280 ||
    video.height !== 720 ||
    !(Number(video.duration) > 0)
  )
    throw Error("Invalid video dimensions or duration");
  return Number(video.duration);
}

export function render(
  directory: string,
  rows: ReturnType<typeof compare>,
  base: Samples,
  head: Samples,
) {
  const filters = [base, head].map((samples, i) => {
    let chain = `[${i}:v]setpts=PTS-STARTPTS,drawtext=text=${i ? "head" : "base"}:x=20:y=16:fontsize=32:fontcolor=white:box=1:boxcolor=black@0.8:boxborderw=6`;
    for (const { name, result } of rows) {
      if (result === "pass") continue;
      const start = samples[name].seconds;
      chain += `,drawtext=text='${result} ${name}':x=20:y=62:fontsize=26:box=1:boxcolor=black@0.8:boxborderw=5:fontcolor=${result === "changed" ? "red" : "orange"}:enable='between(t,${start},${start + 0.6})'`;
    }
    return chain + `[v${i}]`;
  });
  filters.push("[v0][v1]hstack[v]", "[0:a][1:a]amix=inputs=2[a]");
  execFileSync(
    "ffmpeg",
    [
      "-v",
      "error",
      "-y",
      "-i",
      join(directory, "base.mp4"),
      "-i",
      join(directory, "head.mp4"),
      "-filter_complex",
      filters.join(";"),
      "-map",
      "[v]",
      "-map",
      "[a]",
      "-threads",
      "4",
      "-c:v",
      "libx264",
      "-preset",
      "veryfast",
      "-c:a",
      "aac",
      join(directory, "comparison.mp4"),
    ],
    { timeout: 600000 },
  );
}
