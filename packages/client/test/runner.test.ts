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
import {
  ListToolsRequestSchema,
  CallToolRequestSchema,
} from "@modelcontextprotocol/sdk/types.js";
import { connect, run, serverVersion, test as scenario } from "../src/index.js";
import {
  compare,
  entitiesMatch,
  imageDistance,
  type Sample,
} from "../src/compare.js";
import nbt from "prismarine-nbt";
import { prepareWorld, fixedOptions } from "../src/world.js";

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
    "other:value\r\ngfx_toggleclouds:1\r\nshow_jump_tip_times_remain:3\r\n",
  );
  assert.match(result, /other:value/);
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
test("retries failed setup and always releases both leases", async (t) => {
  const dir = temp(t);
  const calls: number[] = [];
  const ledger = join(dir, "ledger");
  const entry = await run(
    scenario("demo", async () => {}),
    {
      out: join(dir, "out"),
      repo: "demo",
      refs: ["a", "b"],
      ledger,
      lease: (attempt, budget) => ({
        async start() {
          assert.equal(budget, 0.5);
          throw Error("No capacity");
        },
        async stop() {
          calls.push(attempt);
          return { cost: 0 };
        },
      }),
    },
  );
  assert.equal(entry.result, "neutral");
  assert.deepEqual(calls, [0, 1]);
  assert.equal(readFileSync(ledger, "utf8").trim().split("\n").length, 2);
});
test("runs a pair and a noise control through the SDK, renders a marked clip with audio", async (t) => {
  const dir = temp(t);
  const clip = join(dir, "source.mp4");
  execFileSync("ffmpeg", [
    "-v",
    "error",
    "-f",
    "lavfi",
    "-i",
    "color=s=1280x720",
    "-f",
    "lavfi",
    "-i",
    "sine",
    "-t",
    "1",
    "-threads",
    "2",
    clip,
  ]);
  const [client, transport] = InMemoryTransport.createLinkedPair();
  const server = new Server(
    { name: "bedrock-mcp", version: serverVersion },
    { capabilities: { tools: {} } },
  );
  const calls: string[] = [];
  let head = false;
  const replies: Record<string, unknown> = {
    game_status: { running: false },
    game_launch: { already_running: false },
    game_stop: {},
    world_open: {},
    automation_connect: {},
    content_log_read: { entries: [], cursor: "1" },
    game_reload: { world_back: true },
    scene_reset: { ok: true, warm_up: { done: true } },
    input_send: {},
    video_start: {},
    video_stop: { path: clip, captured_frames: 30 },
    frame_capture: {},
    block_inspect: {},
    command_execute: {},
    inventory_get: {},
  };
  server.setRequestHandler(ListToolsRequestSchema, async () => ({
    tools: Object.keys(replies).map((name) => ({
      name,
      inputSchema: { type: "object" as const },
    })),
  }));
  server.setRequestHandler(CallToolRequestSchema, async ({ params }) => {
    const { name, arguments: args } = params;
    calls.push(name);
    if (name === "game_reload") head = (args?.packs as string[])[0] === "head";
    if (name === "frame_capture")
      return {
        content: [
          {
            type: "image",
            mimeType: "image/png",
            data: (head ? white : black).toString("base64"),
          },
        ],
      };
    const data =
      name === "command_execute"
        ? {
            ok: true,
            status_message: JSON.stringify({
              player: {
                location: entity(0).location,
                dimension: "overworld",
                yaw: 0,
                pitch: 0,
                riding: null,
              },
              inventory: {},
              entities: [],
            }),
          }
        : name === "block_inspect"
          ? { id: head ? "diamond_block" : "gold_block", states: {} }
          : replies[name];
    return { content: [{ type: "text", text: JSON.stringify(data) }] };
  });
  await server.connect(transport);
  const out = join(dir, "out");
  let stops = 0;
  const entry = await run(
    scenario("marker", async ({ game }) => {
      await game.sterileWorld();
      await game.checkpoint("placed", { blocks: [entity(0).location] });
    }),
    {
      out,
      repo: "demo",
      refs: ["a", "b"],
      noise: true,
      ledger: join(dir, "runs"),
      lease: () => ({
        async start() {
          return {
            server: client,
            gpu: "demo",
            base: ["base"],
            head: ["head"],
          };
        },
        async stop() {
          stops++;
          return { cost: 0 };
        },
      }),
    },
  );
  assert.equal(entry.result, "regression", entry.cause ?? "");
  assert.deepEqual(entry.changed, ["placed"]);
  assert.deepEqual(entry.flaky, []);
  assert.equal(stops, 1);
  assert.equal(calls.filter((name) => name === "game_reload").length, 3);
  assert.equal(calls.at(-1), "game_stop");
  assert.deepEqual(
    JSON.parse(readFileSync(join(out, "0/report.json"), "utf8"))[0].changed,
    ["blocks", "image"],
  );
  const result = JSON.parse(
    execFileSync(
      "ffprobe",
      [
        "-v",
        "error",
        "-show_streams",
        "-of",
        "json",
        join(out, "0/comparison.mp4"),
      ],
      { encoding: "utf8" },
    ),
  );
  assert.equal(result.streams[0].width, 2560);
  assert.equal(result.streams[1].codec_type, "audio");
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
  const fixture = { shared, template, bridge, base: ["examples/base"] };
  prepareWorld(fixture);
  const world = join(shared, "minecraftWorlds", "Scenario");
  assert.deepEqual(readdirSync(join(world, "behavior_packs")), [
    "bridge",
    "checkpoint",
  ]);
  assert.deepEqual(readdirSync(join(shared, "development_behavior_packs")), [
    "test-1",
  ]);
  assert.throws(() => prepareWorld(fixture), /must have no worlds/);
});

test("refuses to drive a different process than the one leased", async (t) => {
  const dir = temp(t);
  const calls: string[] = [];
  const result = await run(
    scenario("isolated", async () => {}),
    {
      out: join(dir, "out"),
      ledger: join(dir, "ledger"),
      repo: "demo",
      refs: ["a", "b"],
      lease: () => ({
        async start() {
          const [client, transport] = InMemoryTransport.createLinkedPair();
          const server = new Server(
            { name: "bedrock-mcp", version: serverVersion },
            { capabilities: { tools: {} } },
          );
          server.setRequestHandler(ListToolsRequestSchema, async () => ({
            tools: ["game_status", "game_launch", "game_stop"].map((name) => ({
              name,
              inputSchema: { type: "object" as const },
            })),
          }));
          server.setRequestHandler(
            CallToolRequestSchema,
            async ({ params }) => {
              calls.push(params.name);
              return {
                content: [
                  {
                    type: "text",
                    text: JSON.stringify({ running: true, pid: 42 }),
                  },
                ],
              };
            },
          );
          await server.connect(transport);
          return {
            server: client,
            gpu: "demo",
            menu: { pid: 21, world: "Demo" },
            base: ["base"],
            head: ["head"],
          };
        },
        async stop() {
          return { cost: 0 };
        },
      }),
    },
  );
  assert.equal(result.result, "neutral");
  assert.deepEqual(calls, ["game_status", "game_status"]);
});
