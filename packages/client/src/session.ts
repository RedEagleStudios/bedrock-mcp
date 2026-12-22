import { test, type TestInfo } from "@playwright/test";
import { join } from "node:path";
import { copyFileSync, mkdirSync } from "node:fs";
import { connect } from "./client.js";
import { Game, SetupError, type Options } from "./game.js";
import { local } from "./local.js";
import { prepareMenu } from "./menu.js";
import { compare, type Samples } from "./compare.js";
import { render, probe } from "./video.js";

export type Host = {
  server: Parameters<typeof connect>[0];
  gpu: string;
  base: string[];
  head: string[];
  menu?: { pid: number; world: string };
  pull?: (remote: string, path: string) => Promise<void>;
};
export type Lease = {
  start(): Promise<Host>;
  stop(): Promise<{ cost: number }>;
};
export type LeaseFactory = (attempt: number, budget: number) => Lease;
export type Settings = Options & {
  host: { lease: LeaseFactory } | undefined;
  base: string[];
  head: string[];
  costCap: number;
};
export class Session {
  client?: Awaited<ReturnType<typeof connect>>;
  lease?: Lease;
  host?: Host;
  pid?: number;
  game!: Game;
  constructor(
    readonly info: TestInfo,
    readonly options: Settings,
  ) {}
  attempt = 0;
  started = Date.now();
  async open() {
    try {
      await this.start(this.attempt);
    } catch (error) {
      await this.retry(error);
    }
  }
  async retry(error: unknown) {
    this.info.annotations.push({
      type: "setup failure",
      description: String(error),
    });
    await this.stop();
    if (this.attempt === 1) {
      this.info.skip(true, "Setup failed twice. " + String(error));
      return;
    }
    this.attempt++;
    this.started = Date.now();
    await this.open();
  }
  private async start(attempt: number) {
    const { options: o } = this;
    this.info.annotations.push({
      type: "packs",
      description: JSON.stringify([o.base, o.head]),
    });
    const dir = this.info.outputPath(String(attempt));
    mkdirSync(dir, { recursive: true });
    if (!(o.costCap > 0 && o.costCap <= 1))
      throw Error("Expected cost cap in (0,1]");
    this.lease = o.host
      ? o.host.lease(attempt, o.costCap / 2)
      : local(o.base.length ? o.base : o.head, o.head, o.subpacks);
    const host = (this.host = await this.lease.start());
    const client = (this.client = await connect(host.server));
    const { tools } = client;
    const status = (await tools.game_status()).data;
    if (host.menu) {
      if (!host.menu.pid || host.menu.pid !== status.pid)
        throw Error("Unexpected process at menu");
      await tools.game_launch({ pid: host.menu.pid });
      this.pid = host.menu.pid;
    } else {
      if (status.running) throw Error("Refusing an existing game");
      const { data } = await tools.game_launch({
        headless: "1280x720",
        timeout_ms: 120000,
      });
      if (data.already_running) throw Error("Game started by another process");
      this.pid = data.pid;
      await prepareMenu(tools);
    }
    const folder = host.menu?.world ?? "Scenario";
    let ocr = false;
    try {
      const { data } = await tools.world_open({ name: folder });
      ocr = data.waited?.detail?.source === "ocr";
      await tools.automation_connect();
    } catch (error) {
      // Preserve the original startup failure even when the game has exited.
      const frame = await tools
        .frame_capture({ max_width: 1280 })
        .catch(() => undefined);
      if (frame?.images[0])
        await this.info.attach("World selection", {
          body: frame.images[0],
          contentType: "image/png",
        });
      throw error;
    }
    this.game = new Game(tools, dir, o, host.head, folder, ocr);
  }
  async alive() {
    try {
      const status = await this.client?.tools.game_status();
      return !!this.pid && status?.data.pid === this.pid && status.data.running;
    } catch {
      return false;
    }
  }
  async stop() {
    if (!this.lease) return;
    const lease = this.lease;
    this.lease = undefined;
    this.info.annotations.push({
      type: "gpu",
      description: this.host?.gpu ?? "unavailable",
    });

    try {
      if (!this.host?.menu && (await this.alive()))
        await this.client?.tools.game_stop();
    } finally {
      try {
        await this.client?.close();
      } finally {
        this.client = undefined;
        this.pid = undefined;
        this.host = undefined;

        const { cost } = await lease.stop();
        this.info.annotations.push({
          type: "elapsed",
          description: String((Date.now() - this.started) / 1000),
        });
        this.info.annotations.push({ type: "cost", description: String(cost) });
        if (
          !Number.isFinite(cost) ||
          cost < 0 ||
          cost > this.options.costCap / 2
        )
          throw Error("Lease exceeded its attempt budget");
      }
    }
  }
  async play(body: () => Promise<void>) {
    const { game, options: o, info, host } = this;
    const compareRuns = o.mode === "compare" && o.base.length > 0;
    if (
      (compareRuns || o.mode === "update") &&
      (!host!.head.length || !host!.base.length)
    )
      throw new SetupError("Supply --base and --head");
    const runs: Record<string, Samples> = {};
    const labels = compareRuns
      ? o.noise
        ? ["base", "repeat", "head"]
        : ["base", "head"]
      : [o.mode === "update" ? "update" : "head"];
    for (const label of labels)
      await test.step(label, async () => {
        try {
          await game.begin(label, label === "head" ? host!.head : host!.base);
        } catch (e) {
          throw new SetupError(String(e));
        }
        let bodyError: unknown;
        try {
          await body();
        } catch (e) {
          bodyError = e;
          if (!(await this.alive()) || label === "base" || label === "repeat")
            throw new SetupError(String(e));
          throw e;
        } finally {
          try {
            const remote = await game.finish();
            if (remote) {
              const path = join(game.directory, label + ".mp4");
              if (host!.pull) await host!.pull(remote, path);
              else copyFileSync(remote, path);
              const duration = probe(path);
              if (
                Object.values(game.samples).some((s) => s.seconds >= duration)
              )
                throw Error("Incomplete recording");
              await info.attach(label + " video", {
                path,
                contentType: "video/mp4",
              });
            }
          } catch (e) {
            throw new SetupError(
              (bodyError ? "Test error. " + String(bodyError) + "\n" : "") +
                "Capture failed. " +
                String(e),
            );
          }
        }
        runs[label] = game.samples;
        if (label === "base" || label === "repeat") {
          const errors = await game.logs();
          if (errors.length)
            throw new SetupError(
              "Baseline content errors " + JSON.stringify(errors),
            );
        }
      });
    if (!compareRuns) return;
    const rows = compare(runs.base, runs.head, runs.repeat);
    if (o.record) {
      render(game.directory, rows, runs.base, runs.head);
      await info.attach("Comparison", {
        path: join(game.directory, "comparison.mp4"),
        contentType: "video/mp4",
      });
    }
    for (const row of rows)
      await test.step("Compare " + row.name, async () => {
        await info.attach("Pixel diff", {
          path: runs.head[row.name].image + ".diff.png",
          contentType: "image/png",
        });
        await info.attach("Comparison state", {
          body: JSON.stringify(row),
          contentType: "application/json",
        });
        if (row.result !== "pass")
          info.annotations.push({ type: row.result, description: row.name });
      });
    const changed = rows.filter((r) => r.result === "changed");
    if (changed.length) throw Error("Regression " + JSON.stringify(changed));
  }
}
