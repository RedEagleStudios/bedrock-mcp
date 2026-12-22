import { isDeepStrictEqual } from "node:util";
import pixelmatch from "pixelmatch";
import { writeFileSync, readFileSync } from "node:fs";
import { PNG } from "pngjs";

export type Point = { x: number; y: number; z: number };
type Entity = {
  type: string;
  location: Point;
  drop?: { id: string; amount: number } | null;
};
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
type Visual = {
  visual: true;
  seconds: number;
  image: string;
  threshold: number;
  errors: string[];
};
export type Samples = Record<string, Sample | Visual>;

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
      a.type === b.type &&
      isDeepStrictEqual(a.drop, b.drop) &&
      distance(a.location, b.location) <= tolerance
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

// Report the largest fraction of changed pixels in any 80 by 80 region.
export function imageDistance(a: Buffer, b: Buffer, path?: string) {
  const [left, right] = [a, b].map((bytes) => PNG.sync.read(bytes));
  const { width, height } = left;
  if (width !== right.width || height !== right.height) {
    if (path) writeFileSync(path, b);
    return 1;
  }
  const diff = new PNG({ width, height });
  pixelmatch(left.data, right.data, diff.data, width, height, {
    threshold: 0.12,
    diffMask: true,
  });
  const cols = Math.ceil(width / 80);
  const counts = new Uint32Array(cols * Math.ceil(height / 80));
  for (let i = 0; i < width * height; i++)
    if (diff.data[i * 4 + 3])
      counts[
        Math.floor(i / (width * 80)) * cols + Math.floor((i % width) / 80)
      ]++;
  if (path) writeFileSync(path, PNG.sync.write(diff));
  return Math.max(...counts) / (Math.min(width, 80) * Math.min(height, 80));
}

export function differences(
  a: Sample | Visual,
  b: Sample | Visual,
  path?: string,
) {
  const changed: string[] = [];
  if (!("visual" in a) && !("visual" in b)) {
    for (const field of ["blocks", "inventory", "errors"] as const)
      if (!isDeepStrictEqual(a[field], b[field])) changed.push(field);
    for (const field of ["yaw", "pitch", "dimension", "riding"] as const)
      if (a.player[field] !== b.player[field]) changed.push(field);
    if (distance(a.player.location, b.player.location) > a.tolerance)
      changed.push("position");
    if (!entitiesMatch(a.entities, b.entities, a.tolerance))
      changed.push("entities");
  } else if ("visual" in a !== "visual" in b)
    throw Error("Checkpoint kind changed");
  const score = imageDistance(
    readFileSync(a.image),
    readFileSync(b.image),
    path,
  );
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
    const diff = differences(
      base[name],
      head[name],
      head[name].image + ".diff.png",
    );
    const noise = repeat ? differences(base[name], repeat[name]).changed : [];
    return {
      name,
      ...diff,
      noise,
      result: noise.length ? "flaky" : diff.changed.length ? "changed" : "pass",
    };
  });
}
