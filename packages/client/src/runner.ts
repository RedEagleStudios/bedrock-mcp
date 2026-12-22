import {
  appendFileSync,
  copyFileSync,
  mkdirSync,
  writeFileSync,
} from "node:fs";
import { join, resolve } from "node:path";
import { connect } from "./client.js";
import { compare } from "./compare.js";
import { Game } from "./game.js";
import { prepareMenu } from "./menu.js";
import { probe, render } from "./video.js";
import { prepareWorld, type Profile } from "./world.js";

export function test(
  name: string,
  body: (context: { game: Game }) => Promise<void>,
) {
  return { name, body };
}
type Scenario = ReturnType<typeof test>;
export type Host = {
  server: Parameters<typeof connect>[0];
  gpu: string;
  base: string[];
  head: string[];
  profile?: Omit<Profile, "base">;
  /** A dedicated test process already at its main menu. The lease owns its lifetime. */
  menu?: { pid: number; world: string };
  pull?: (remote: string, local: string) => Promise<void>;
};
export type Lease = {
  start: () => Promise<Host>;
  stop: () => Promise<{ cost: number }>;
};
export type RunOptions = {
  out: string;
  ledger: string;
  repo: string;
  refs: [string, string];
  noise?: boolean;
  lease: (attempt: number, budget: number) => Lease;
};

async function replay(
  host: Host,
  scenario: Scenario,
  directory: string,
  noise: boolean,
) {
  const client = await connect(host.server);
  const { tools } = client;
  let launched = false;
  try {
    const status = await tools.game_status();
    if (host.menu) {
      if (host.profile || status.data.pid !== host.menu.pid || !host.menu.pid)
        throw Error("Expected a dedicated test process with a prepared world");
      await tools.game_launch({ pid: host.menu.pid });
    } else {
      if (status.data.running)
        throw Error("Use a dedicated game host with Minecraft stopped");
      if (host.profile) prepareWorld({ ...host.profile, base: host.base });
      // Startup can fail after creating the game process, before the menu appears.
      launched = true;
      const launch = await tools.game_launch({
        headless: "1280x720",
        timeout_ms: 120000,
      });
      if (launch.data.already_running) {
        launched = false;
        throw Error("Refusing to use an existing game");
      }
    }
    if (host.profile) await prepareMenu(tools);
    await tools.world_open({ name: host.menu?.world ?? "Scenario" });
    await tools.automation_connect();
    async function play(label: string, packs: string[]) {
      const game = new Game(tools, directory, label);
      await game.load(packs);
      let remote: string;
      try {
        await scenario.body({ game });
        remote = await game.finish();
      } catch (error) {
        try {
          await game.abort();
        } catch (cleanup) {
          throw Error(`${error}. Recording cleanup also failed. ${cleanup}`);
        }
        throw error;
      }
      const path = join(directory, label + ".mp4");
      if (host.pull) await host.pull(remote, path);
      else copyFileSync(remote, path);
      const duration = probe(path);
      writeFileSync(
        join(directory, label + ".json"),
        JSON.stringify(game.samples, null, 2),
      );
      if (!Object.keys(game.samples).length) throw Error("No checkpoints");
      for (const [name, sample] of Object.entries(game.samples)) {
        if (sample.seconds >= duration) throw Error("Incomplete recording");
        if (label !== "head" && sample.errors.length)
          throw Error(`Baseline content errors at ${name}`);
      }
      return game.samples;
    }
    const base = await play("base", host.base);
    const repeat = noise ? await play("repeat", host.base) : undefined;
    const head = await play("head", host.head);
    if (host.menu) await tools.world_leave();
    return { base, repeat, head };
  } finally {
    try {
      if (launched) await tools.game_stop();
    } finally {
      await client.close();
    }
  }
}

export async function run(scenario: Scenario, options: RunOptions) {
  mkdirSync(options.out);
  for (let attempt = 0; attempt < 2; attempt++) {
    const directory = resolve(options.out, String(attempt));
    mkdirSync(directory);
    const start = Date.now();

    let gpu: string | null = null,
      cost: number | null = null,
      cause: string | null = null;
    let result: "pass" | "regression" | "neutral" = "neutral";
    let cleanupFailed = false;
    let changed: string[] = [];
    let flaky: string[] = [];
    try {
      const lease = options.lease(attempt, 0.5);
      let samples;
      try {
        const host = await lease.start();
        gpu = host.gpu;
        samples = await replay(host, scenario, directory, !!options.noise);
      } finally {
        try {
          cost = (await lease.stop()).cost;
        } catch (error) {
          cleanupFailed = true;
          throw error;
        }
      }
      const { base, repeat, head } = samples;
      const rows = compare(base, head, repeat);
      writeFileSync(
        join(directory, "report.json"),
        JSON.stringify(rows, null, 2),
      );
      render(directory, rows, base, head);
      changed = rows
        .filter((row) => row.result === "changed")
        .map((row) => row.name);
      flaky = rows
        .filter((row) => row.result === "flaky")
        .map((row) => row.name);
      result = changed.length ? "regression" : "pass";
    } catch (error) {
      cause = String(error);
    }
    const entry = {
      time: new Date(start).toISOString(),
      repo: options.repo,
      refs: options.refs,
      scenario: scenario.name,
      attempt,
      gpu,
      result,
      changed,
      flaky,
      cause,
      cost,
      seconds: (Date.now() - start) / 1000,
    };
    appendFileSync(options.ledger, JSON.stringify(entry) + "\n");
    if (cleanupFailed) throw Error(`Host shutdown failed. ${cause}`);
    if (result !== "neutral" || attempt === 1) return entry;
  }
  throw Error("No attempts");
}
