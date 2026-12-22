import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { setTimeout as wait } from "node:timers/promises";
import type { Tools } from "./client.js";
import type { Point, Samples, State } from "./compare.js";

export type CheckpointOptions = {
  blocks?: Point[];
  positionTolerance?: number;
  imageThreshold?: number;
};
export class Game {
  readonly samples: Samples = Object.create(null);
  private started = 0;
  private cursor?: string;
  constructor(
    readonly tools: Tools,
    private directory: string,
    private label: string,
  ) {}

  async command(command: string) {
    const { data } = await this.tools.command_execute({ command });
    if (!data.ok) throw Error(`Command failed. ${data.status_message}`);
    return data.status_message;
  }

  async load(packs: string[]) {
    const { data } = await this.tools.content_log_read({ levels: ["error"] });
    if (!data.cursor) throw Error("Missing content log cursor");
    this.cursor = String(data.cursor);
    const reload = await this.tools.game_reload({ packs });
    if (!reload.data.world_back) throw Error("World did not reopen");
  }

  async sterileWorld() {
    if (this.started) throw Error("Only one reset per test");
    await this.tools.input_send({ release_all: true });
    for (const rule of [
      "doMobSpawning false",
      "doDaylightCycle false",
      "doWeatherCycle false",
      "randomTickSpeed 0",
      "doMobLoot false",
    ])
      await this.command("gamerule " + rule);
    const { data } = await this.tools.scene_reset({
      teleport: { x: 0.5, y: -60, z: 0.5, yaw: 0, pitch: 0 },
      gamemode: "creative",
      time: "noon",
      weather: "clear",
      clear_entities: true,
      clear_inventory: true,
      effects: [],
      perspective: "first_person",
      warm_up: true,
      settle_ms: 500,
    });
    if (!data.ok || !(data.warm_up as { done: boolean })?.done)
      throw Error("Scene reset or warm-up failed. " + JSON.stringify(data));
    await this.command("tp @s 0.5 -60 0.5 0 0");
    await this.tools.video_start({ audio: true, fps: 60 });
    this.started = performance.now();
  }

  async wait(ms: number) {
    if (!Number.isFinite(ms) || ms < 0 || ms > 60000)
      throw Error("Wait must be between 0 and 60000 ms");
    await wait(ms);
  }

  async checkpoint(
    name: string,
    {
      blocks = [],
      positionTolerance = 0,
      imageThreshold = 0,
    }: CheckpointOptions = {},
  ) {
    if (!this.started) throw Error("Call sterileWorld first");
    if (
      !/^[a-zA-Z0-9_-]{1,48}$/.test(name) ||
      Object.hasOwn(this.samples, name)
    )
      throw Error("Invalid or repeated checkpoint name");
    if (
      !(
        imageThreshold >= 0 &&
        imageThreshold <= 1 &&
        Number.isFinite(positionTolerance) &&
        positionTolerance >= 0
      ) ||
      blocks.length > 32
    )
      throw Error("Invalid comparison options");
    const seconds = (performance.now() - this.started) / 1000;
    const state = JSON.parse(
      String(await this.command("scenario:checkpoint")),
    ) as State;
    const frame = await this.tools.frame_capture({ max_width: 1280 });
    const image = join(this.directory, `${this.label}-${name}.png`);
    writeFileSync(image, frame.images[0]);
    state.inventory = (await this.tools.inventory_get()).data;
    const observed = [];
    for (const location of blocks) {
      const { data } = await this.tools.block_inspect({ location });
      if (!data.id || !data.states) throw Error("Missing block state");
      observed.push({ location, id: data.id, states: data.states });
    }
    const { data } = await this.tools.content_log_read({
      levels: ["error"],
      since: this.cursor,
    });
    if (data.dropped || !data.cursor) throw Error("Incomplete log");
    this.cursor = String(data.cursor);
    const errors = (data.entries as { message: string }[])
      .map((e) => e.message)
      .sort();
    this.samples[name] = {
      ...state,
      seconds,
      image,
      blocks: observed,
      errors,
      tolerance: positionTolerance,
      threshold: imageThreshold,
    };
    return state;
  }

  async finish() {
    if (!this.started) throw Error("Missing sterileWorld");
    await this.tools.input_send({ release_all: true });
    await wait(700);
    this.started = 0;
    const { data } = await this.tools.video_stop();
    if (!data.captured_frames || typeof data.path !== "string")
      throw Error("Capture failed");
    return data.path;
  }

  async abort() {
    if (!this.started) return;
    try {
      await this.tools.input_send({ release_all: true });
    } finally {
      await this.tools.video_stop();
    }
  }
}
