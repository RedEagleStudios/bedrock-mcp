import { strict as assert } from "node:assert";
import { test } from "node:test";
import { execFileSync } from "node:child_process";
import {
  mkdirSync,
  readdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { PNG } from "pngjs";
import { InMemoryTransport } from "@modelcontextprotocol/sdk/inMemory.js";
import { Server } from "@modelcontextprotocol/sdk/server/index.js";
import { connect, serverVersion } from "../src/index.js";
import {
  compare,
  entitiesMatch,
  imageDistance,
  type Sample,
} from "../src/compare.js";
import nbt from "prismarine-nbt";
import { packVersion, prepareWorld, fixedOptions } from "../src/world.js";

const entity = (x: number, type = "cow") => ({
  location: { x, y: 0, z: 0 },
  type,
});
const frame = (color: number) => {
  const png = new PNG({ width: 1280, height: 720 });
  png.data.fill(color);
  for (let i = 3; i < png.data.length; i += 4) png.data[i] = 255;
  return PNG.sync.write(png);
};
const black = frame(0),
  white = frame(255);
function temp(t: { after: (fn: () => void) => void }) {
  const dir = mkdtempSync(join(tmpdir(), "scenarios-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}
test("matches by type and location, reassigning a shared candidate", () => {
  assert(entitiesMatch([entity(1), entity(0)], [entity(0), entity(2)], 1));
  assert(!entitiesMatch([entity(0), entity(0)], [entity(0), entity(2)], 1));
  assert(!entitiesMatch([entity(0)], [entity(0, "pig")], 1));
  assert(!entitiesMatch([], [entity(0)], 1));
});
test("compares state, tolerance boundaries and noisy checkpoints", (t) => {
  const dir = temp(t);
  const image = join(dir, "a.png");
  writeFileSync(image, black);
  const sample: Sample = {
    player: {
      location: entity(0).location,
      dimension: "overworld",
      yaw: 0,
      pitch: 0,
      riding: null,
    },
    inventory: {},
    blocks: [],
    errors: [],
    entities: [],
    threshold: 0.01,
    tolerance: 1,
    image,
    seconds: 0,
  };
  const a = { start: sample },
    b = structuredClone(a);
  b.start.player.location.x = 1;
  assert.equal(compare(a, b)[0].result, "pass");
  b.start.player.location.x = 2;
  b.start.player.riding = "boat";
  b.start.player.pitch = 1;
  b.start.player.yaw = 2;
  b.start.inventory = { slot: 1 };
  b.start.blocks = ["stone"];
  b.start.errors = ["missing texture"];
  b.start.image = join(dir, "b.png");
  writeFileSync(b.start.image, white);
  assert.deepEqual(compare(a, b, a)[0].changed, [
    "blocks",
    "inventory",
    "errors",
    "yaw",
    "pitch",
    "riding",
    "position",
    "image",
  ]);
  assert.equal(compare(a, b, b)[0].result, "flaky");
  assert.equal(imageDistance(black, black), 0);
  assert(Math.abs(imageDistance(black, white) - 1) < 1e-8);
});
test("pins view and hints without changing unrelated settings", () => {
  const result = fixedOptions(
    "other:value\r\ndev_overlay:1\r\ngfx_toggleclouds:1\r\nshow_jump_tip_times_remain:3\r\n",
  );
  assert.match(result, /other:value/);
  assert.doesNotMatch(result, /dev_overlay/);
  assert.match(result, /gfx_toggleclouds:0/);
  assert.match(result, /show_jump_tip_times_remain:0/);
  assert.equal(fixedOptions(result), result);
});
test("rejects a server with a different version", async () => {
  const [client, transport] = InMemoryTransport.createLinkedPair();
  const server = new Server(
    { name: "bedrock-mcp", version: "0.0.0" },
    { capabilities: { tools: {} } },
  );
  await server.connect(transport);
  await assert.rejects(connect(client), /Expected bedrock-mcp/);
});
test("embeds the Bridge only in the new world and refuses to overwrite it", (t) => {
  const shared = temp(t);
  const template = join(shared, "template");
  const bridge = join(shared, "bridge");
  for (const dir of [
    join(template, "db"),
    bridge,
    join(shared, "minecraftpe"),
    join(shared, "minecraftWorlds"),
  ])
    mkdirSync(dir, { recursive: true });
  const metadata = nbt.writeUncompressed(
    {
      name: "",
      type: "compound",
      value: {
        Generator: { type: "int", value: 2 },
        RandomSeed: { type: "long", value: [0, 42] },
      },
    },
    "little",
  );
  writeFileSync(
    join(template, "level.dat"),
    Buffer.concat([Buffer.alloc(8), metadata]),
  );
  writeFileSync(join(template, "levelname.txt"), "Example");
  writeFileSync(join(shared, "minecraftpe", "options.txt"), "");
  writeFileSync(
    join(bridge, "manifest.json"),
    JSON.stringify({
      header: { uuid: "demo", version: [1, 0, 0] },
      modules: [{ type: "script" }],
    }),
  );
  const resource = join(shared, "resource");
  mkdirSync(resource);
  writeFileSync(
    join(resource, "manifest.json"),
    JSON.stringify({
      header: { uuid: "rp", version: "1.2.3" },
      modules: [{ type: "resources" }],
      subpacks: [{ folder_name: "blue" }],
    }),
  );
  const fixture = {
    shared,
    template,
    bridge,
    base: ["examples/base", resource],
    subpacks: { rp: "blue" },
  };
  prepareWorld(fixture);
  const world = join(shared, "minecraftWorlds", "Scenario");
  assert.deepEqual(readdirSync(join(world, "behavior_packs")), [
    "bridge",
    "checkpoint",
  ]);
  assert.deepEqual(readdirSync(join(shared, "development_behavior_packs")), [
    "test-1",
  ]);
  assert.deepEqual(
    JSON.parse(readFileSync(join(world, "world_resource_packs.json"), "utf8")),
    [{ pack_id: "rp", version: [1, 2, 3], subpack: "blue" }],
  );
  assert.throws(() => prepareWorld(fixture), /must have no worlds/);
});

test("runs real Playwright against a simulated MCP host", (t) => {
  const dir = temp(t);
  const outcomes = {
    control: ["passed"],
    regression: ["regression"],
    failure: ["setup failure", "setup failure"],
    recovered: ["setup failure", "passed"],
    noise: ["flaky"],
    update: ["passed"],
    rejoin: ["setup failure", "setup failure"],
  };
  for (const [mode, expected] of Object.entries(outcomes)) {
    const path = join(dir, mode);
    mkdirSync(path);
    const ledger = join(path, "runs.jsonl"),
      stop = join(path, "stop");
    const run = () =>
      execFileSync(
        process.execPath,
        [
          "../dist/cli.js",
          "run",
          "--base",
          ".",
          "--head",
          ".",
          "--output",
          join(path, "output"),
        ],
        {
          cwd: join(process.cwd(), "test"),
          env: {
            ...process.env,
            STOP_LOG: stop,
            BEDROCK_LEDGER: ledger,
            PLAYWRIGHT_HTML_OUTPUT_DIR: join(path, "html"),
            SIMULATION: mode,
          },
          timeout: 35000,
          stdio: "pipe",
        },
      );
    if (mode === "regression") assert.throws(run);
    else run();
    const entries = readFileSync(ledger, "utf8")
      .trim()
      .split("\n")
      .map((line) => JSON.parse(line));
    assert.deepEqual(
      entries.map((e) => e.result),
      expected,
    );
    assert.equal(
      readFileSync(stop, "utf8"),
      expected.length === 2 ? "01" : "0",
    );
    assert(readFileSync(join(path, "html", "index.html")).length > 0);
  }
});
test("converts manifest versions to numeric world references", () => {
  assert.deepEqual(packVersion("1.2.3"), [1, 2, 3]);
  assert.throws(() => packVersion("1.2"));
});
