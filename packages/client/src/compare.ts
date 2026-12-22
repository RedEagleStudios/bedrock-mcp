import { isDeepStrictEqual } from "node:util";
import { readFileSync } from "node:fs";
import { PNG } from "pngjs";

export type Point = { x: number; y: number; z: number };
type Entity = { type: string; location: Point };
export type State = {
  player: {
    location: Point;
    dimension: string;
    yaw: number;
    pitch: number;
    riding: string | null;
  };
  inventory: unknown;
  entities: Entity[];
};
export type Sample = State & {
  seconds: number;
  image: string;
  blocks: unknown[];
  errors: string[];
  threshold: number;
  tolerance: number;
};
export type Samples = Record<string, Sample>;

function distance(a: Point, b: Point) {
  return Math.hypot(a.x - b.x, a.y - b.y, a.z - b.z);
}

// Runtime ids change across loads. Allow reassignment when one candidate is shared.
export function entitiesMatch(
  left: Entity[],
  right: Entity[],
  tolerance: number,
) {
  if (left.length !== right.length) return false;
  const owners = new Map<number, number>();
  const choices = left.map((a) =>
    right.flatMap((b, j) =>
      a.type === b.type && distance(a.location, b.location) <= tolerance
        ? [j]
        : [],
    ),
  );
  function assign(i: number, visited: Set<number>): boolean {
    for (const j of choices[i]) {
      if (visited.has(j)) continue;
      visited.add(j);
      const owner = owners.get(j);
      if (owner === undefined || assign(owner, visited)) {
        owners.set(j, i);
        return true;
      }
    }
    return false;
  }
  return left.every((_, i) => assign(i, new Set()));
}

// Average 8x8 cells to suppress shimmer, then weight absolute channel changes by Rec. 709.
export function imageDistance(a: Buffer, b: Buffer) {
  const [left, right] = [a, b].map((bytes) => {
    const frame = PNG.sync.read(bytes);
    if (frame.width !== 1280 || frame.height !== 720)
      throw Error("Expected a 1280x720 frame");
    return frame.data;
  });
  let total = 0;
  for (let y = 0; y < 720; y += 8)
    for (let x = 0; x < 1280; x += 8) {
      let r = 0,
        g = 0,
        b = 0;
      for (let row = y; row < y + 8; row++)
        for (let col = x; col < x + 8; col++) {
          const p = 4 * (1280 * row + col);
          r += left[p] - right[p];
          g += left[p + 1] - right[p + 1];
          b += left[p + 2] - right[p + 2];
        }
      total +=
        0.2126 * Math.abs(r) + 0.7152 * Math.abs(g) + 0.0722 * Math.abs(b);
    }
  return total / (1280 * 720 * 255);
}

export function differences(a: Sample, b: Sample) {
  const changed: string[] = [];
  for (const field of ["blocks", "inventory", "errors"] as const)
    if (!isDeepStrictEqual(a[field], b[field])) changed.push(field);
  for (const field of ["yaw", "pitch", "dimension", "riding"] as const)
    if (a.player[field] !== b.player[field]) changed.push(field);
  if (distance(a.player.location, b.player.location) > a.tolerance)
    changed.push("position");
  if (!entitiesMatch(a.entities, b.entities, a.tolerance))
    changed.push("entities");
  const score = imageDistance(readFileSync(a.image), readFileSync(b.image));
  if (score > a.threshold) changed.push("image");
  return { changed, score };
}

export function compare(base: Samples, head: Samples, repeat?: Samples) {
  const names = Object.keys(base);
  if (
    !names.length ||
    !isDeepStrictEqual(names, Object.keys(head)) ||
    (repeat && !isDeepStrictEqual(names, Object.keys(repeat)))
  )
    throw Error("Checkpoint sequence changed");
  return names.map((name) => {
    const diff = differences(base[name], head[name]);
    const noise = repeat ? differences(base[name], repeat[name]).changed : [];
    return {
      name,
      ...diff,
      noise,
      result: noise.length ? "flaky" : diff.changed.length ? "changed" : "pass",
    };
  });
}
