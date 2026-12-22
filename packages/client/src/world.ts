import {
  cpSync,
  existsSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  realpathSync,
  writeFileSync,
} from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import nbt from "prismarine-nbt";

export function packVersion(value: unknown): number[] {
  const parts =
    typeof value === "string" && /^\d+\.\d+\.\d+$/.test(value)
      ? value.split(".").map(Number)
      : value;
  if (
    !Array.isArray(parts) ||
    parts.length !== 3 ||
    parts.some((n) => !Number.isSafeInteger(n) || n < 0)
  )
    throw Error("Pack version must contain three nonnegative integers");
  return parts;
}

export type Profile = {
  subpacks?: Record<string, string>;
  shared: string;
  template: string;
  bridge: string;
  base: string[];
};

export function fixedOptions(text: string) {
  const values = new Map(
    Object.entries({
      websockets_enabled: 1,
      websocket_encryption: 0,
      content_log_file: 1,
      content_log_gui: 0,
      gfx_toggleclouds: 0,
      gfx_field_of_view: 60,
      gfx_field_of_view_toggle: 0,
      gfx_viewdistance: 96,
      gfx_fullscreen: 0,
      show_learning_Prompts: 0,
      show_control_tips: 0,
      has_dismissed_new_player_flow: 1,
    }),
  );
  const lines = text.split(/\r?\n/).filter((line) => {
    const key = line.split(":")[0];
    if (/^show_.*_tip_times_remain$/.test(key)) values.set(key, 0);
    return line && !key.startsWith("dev_") && !values.has(key);
  });
  return (
    [...lines, ...Array.from(values, ([key, value]) => key + ":" + value)].join(
      "\n",
    ) + "\n"
  );
}

// Only prepare a fresh, disposable profile while the game is stopped.
export function prepareWorld({
  shared,
  template,
  bridge,
  base,
  subpacks = {},
}: Profile) {
  const worlds = join(shared, "minecraftWorlds");
  const settings = join(shared, "minecraftpe", "options.txt");
  for (const file of [worlds, settings]) {
    if (realpathSync(file) !== resolve(file))
      throw Error("Use a disposable profile without links");
  }
  if (readdirSync(worlds).length)
    throw Error("The test profile must have no worlds");
  const meta = readFileSync(join(template, "level.dat"));
  const level = nbt.parseUncompressed(meta.subarray(8), "little");
  if (
    level.value.Generator?.value !== 2 ||
    String(level.value.RandomSeed?.value) !== "42"
  )
    throw Error("Supply a flat world with seed 42");
  const options = fixedOptions(readFileSync(settings, "utf8"));
  const world = join(worlds, "Scenario");
  const refs: { behavior: unknown[]; resource: unknown[] } = {
    behavior: [],
    resource: [],
  };
  const seen = new Set<string>();
  const copies = [
    bridge,
    fileURLToPath(new URL("../checkpoint", import.meta.url)),
    ...base,
  ].map((pack, i) => {
    const {
      header,
      modules,
      subpacks: choices,
    } = JSON.parse(
      readFileSync(join(pack, "manifest.json"), "utf8").replace(/^\uFEFF/, ""),
    );
    const kind = modules.some((m: { type: string }) => m.type === "resources")
      ? "resource"
      : "behavior";
    if (seen.has(header.uuid)) throw Error("Duplicate pack UUID");
    seen.add(header.uuid);
    const parent = join(shared, `development_${kind}_packs`);
    if (
      existsSync(parent) &&
      (realpathSync(parent) !== resolve(parent) || readdirSync(parent).length)
    )
      throw Error("Use empty development pack directories");
    // The Bridge is embedded only in the disposable world.
    const target =
      i < 2
        ? join(world, "behavior_packs", i === 0 ? "bridge" : "checkpoint")
        : join(parent, `test-${i - 1}`);
    const subpack = subpacks[header.uuid];
    if (
      subpack &&
      (kind !== "resource" ||
        !choices?.some(
          (s: { folder_name: string }) => s.folder_name === subpack,
        ))
    )
      throw Error("Unknown resource subpack " + subpack);
    refs[kind].push({
      subpack,
      pack_id: header.uuid,
      version: packVersion(header.version),
    });
    return { pack, target };
  });
  for (const uuid of Object.keys(subpacks))
    if (!seen.has(uuid)) throw Error("Unknown pack UUID " + uuid);
  mkdirSync(world);
  for (const name of ["level.dat", "levelname.txt", "db"])
    cpSync(join(template, name), join(world, name), { recursive: true });
  for (const { pack, target } of copies)
    cpSync(pack, target, { recursive: true, errorOnExist: true, force: false });
  for (const [kind, entries] of Object.entries(refs))
    writeFileSync(
      join(world, `world_${kind}_packs.json`),
      JSON.stringify(entries),
    );
  writeFileSync(settings, options);
}
