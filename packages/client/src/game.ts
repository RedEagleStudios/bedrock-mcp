import { ensureSize } from "./menu.js";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { test } from "@playwright/test";
import type { Tools, Arguments } from "./client.js";
import { snapshot, xyz, type Position } from "./schema.js";
import type { Samples } from "./compare.js";
export type Options = {
  subpacks: Record<string, string>;
  clean: boolean;
  warmUp: boolean;
  record: boolean;
  spawnPoint: Position;
  gamerules: Record<string, boolean | number>;
  time: Arguments["scene_reset"]["time"];
  weather: Arguments["scene_reset"]["weather"];
  mode: "compare" | "update" | "single";
  noise: boolean;
};
import type { Rect, Region } from "./screen.js";
export type CheckpointOptions = {
  mask?: Rect[];
  blocks?: Position[];
  positionTolerance?: number;
  imageThreshold?: number;
};
export class SetupError extends Error {}
export class Game {
  samples: Samples = Object.create(null);
  cursor?: string;
  started = 0;
  recording = false;
  label = "head";
  constructor(
    readonly tools: Tools,
    readonly directory: string,
    readonly config: Options,
    readonly head: string[],
    readonly folder: string,
    private readonly ocr = false,
  ) {}
  async frame(subject: Arguments["camera_frame"]) {
    return this.tools.camera_frame(subject);
  }
  async track<T>(
    track: NonNullable<Arguments["camera_play"]["track"]>,
    drive: () => Promise<T>,
  ): Promise<T> {
    await this.tools.camera_play({ track });
    try {
      return await drive();
    } finally {
      await this.tools.camera_play({ release: true });
    }
  }
  async command(command: string) {
    const { data } = await this.tools.command_execute({ command });
    if (!data.ok) throw Error(command + " failed. " + data.status_message);
    return data.status_message;
  }
  async reload(packs = this.head) {
    if (!packs.length) throw Error("Supply exported packs for reload");
    const { data } = await this.tools.game_reload({
      packs,
      timeout_ms: this.ocr ? 20000 : undefined,
    });
    if (data.world_back) return;
    if (!this.ocr) throw new SetupError("World did not reopen");
    // With only OCR, reload loses its sole in-world signal when the socket
    // closes. Confirm the new connection with a live checkpoint before use.
    try {
      await this.tools.automation_connect();
      await this.state();
    } catch (error) {
      throw new SetupError(
        "Could not confirm the world after reload. " + String(error),
      );
    }
  }
  async rejoin() {
    try {
      await this.tools.world_leave();
      await this.tools.world_open({ name: this.folder });
      await this.tools.automation_connect();
    } catch (error) {
      throw new SetupError("Could not rejoin the test world. " + String(error));
    }
  }
  async logs() {
    const { data } = await this.tools.content_log_read({
      levels: ["error"],
      since: this.cursor,
    });
    if (data.dropped) throw new SetupError("Content log lost entries");
    return data.entries.map((e) => e.message).sort();
  }
  async state() {
    return snapshot.parse(
      JSON.parse(String(await this.command("scenario:checkpoint"))),
    );
  }
  async begin(label: string, packs: string[]) {
    this.label = label;
    this.samples = Object.create(null);
    this.cursor = (
      await this.tools.content_log_read({ levels: ["error"] })
    ).data.cursor;
    if (packs.length) await this.reload(packs);
    const c = this.config;
    await this.tools.input_send({ release_all: true });
    if (c.clean) {
      for (const [key, value] of Object.entries({
        doMobSpawning: false,
        doDaylightCycle: false,
        doWeatherCycle: false,
        randomTickSpeed: 0,
        doMobLoot: false,
        ...c.gamerules,
      }))
        await this.command("gamerule " + key + " " + value);
      const { data } = await this.tools.scene_reset({
        teleport: { ...xyz(c.spawnPoint), yaw: 0, pitch: 0 },
        gamemode: "creative",
        time: c.time,
        weather: c.weather,
        clear_entities: true,
        clear_inventory: true,
        effects: [],
        perspective: "first_person",
        warm_up: c.warmUp,
        settle_ms: 500,
      });
      if (!data.ok || (c.warmUp && !(data.warm_up as { done: boolean })?.done))
        throw new SetupError("Scene reset failed " + JSON.stringify(data));
      await this.command("tp @s " + c.spawnPoint.join(" ") + " 0 0");
    } else if (c.warmUp) await this.tools.scene_reset({ warm_up: true });
    await ensureSize(this.tools);
    if (c.record) {
      await this.tools.video_start({ audio: true, fps: 60 });
      this.recording = true;
    }
    this.started = performance.now();
  }
  async checkpoint(
    name: string,
    {
      mask = [],
      blocks = [],
      positionTolerance = 0,
      imageThreshold = 0.15,
    }: CheckpointOptions = {},
    region?: Region,
  ) {
    if (
      !/^[a-zA-Z0-9_ -]{1,64}$/.test(name) ||
      Object.hasOwn(this.samples, name)
    )
      throw Error("Invalid or duplicate checkpoint " + name);
    if (
      !(
        imageThreshold >= 0 &&
        imageThreshold <= 1 &&
        positionTolerance >= 0 &&
        Number.isFinite(positionTolerance)
      ) ||
      blocks.length > 32
    )
      throw Error("Invalid checkpoint options");
    const seconds = (performance.now() - this.started) / 1000;

    const image = join(this.directory, this.label + "-" + name + ".png");
    const info = test.info();
    if (region) {
      writeFileSync(image, await region.png(mask));
      this.samples[name] = {
        visual: true,
        image,
        seconds,
        errors: [],
        threshold: imageThreshold,
      };
      await info.attach(this.label + " " + name, {
        path: image,
        contentType: "image/png",
      });
      return;
    }
    const {
      player: { mountId, ...player },
      entities,
    } = await this.state();
    const frame = await this.tools.frame_capture({ max_width: 1280 });
    writeFileSync(image, frame.images[0]);
    const observed = [];
    for (const pos of blocks) {
      const location = xyz(pos);
      const {
        data: { id, states },
      } = await this.tools.block_inspect({ location });
      observed.push({ id, states, location });
    }
    const sample = (this.samples[name] = {
      player,
      entities,
      inventory: (await this.tools.inventory_get()).data,
      seconds,
      image,
      blocks: observed,
      errors: await this.logs(),
      threshold: imageThreshold,
      tolerance: positionTolerance,
    });
    await info.attach(this.label + " " + name, {
      path: image,
      contentType: "image/png",
    });
    await info.attach(this.label + " " + name + " state", {
      body: JSON.stringify(sample, null, 2),
      contentType: "application/json",
    });
  }
  async finish() {
    await this.tools.input_send({ release_all: true });
    if (!this.recording) return;
    await delay(700);
    this.recording = false;
    const { data } = await this.tools.video_stop();
    if (!data.captured_frames || typeof data.path !== "string")
      throw new SetupError("Capture failed");
    return data.path;
  }
}
