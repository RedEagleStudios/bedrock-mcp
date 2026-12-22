# TypeScript client and scenario runner

Install Node 22 or newer and put the [released bedrock-mcp binary](https://github.com/RedEagleStudios/bedrock-mcp/releases)
on your PATH. Choose the npm version that matches the server.

```sh
bedrock-mcp --version
npm install @redeaglestudios/bedrock-mcp-test@0.4.2
```

The client includes generated types for every server tool. You can call tools without building
the server or checking out the repository. For recording and comparison, install FFmpeg with
drawtext, an installed font and ffprobe.

## Call tools

```ts
import { connect } from "@redeaglestudios/bedrock-mcp-test";

const client = await connect({ command: "bedrock-mcp" });
try {
  const { data } = await client.tools.game_status();
  console.log(data.running);
} finally {
  await client.close();
}
```

`connect` accepts stdio server parameters or an SDK transport. It rejects a different
server name or version. Pass environment variables explicitly in `env` if your launcher needs
more than the SDK forwards. Every tool has typed arguments. The server supplies input schemas
only, so replies expose JSON fields as unknown and images as buffers. Tool failures throw.

## Write a scenario

A test exports a function and its name. The runner invokes the same function for both builds.
Use trusted scripts and packs only. A scenario has all the permissions of the Node process.

```ts
import { test } from "@redeaglestudios/bedrock-mcp-test";

export default test("pick up an item", async ({ game }) => {
  await game.sterileWorld();
  await game.checkpoint("empty", { imageThreshold: 0.01 });
  await game.command("give @s apple");
  await game.wait(1000);
  await game.checkpoint("apple", { imageThreshold: 0.01 });
});
```

Call `sterileWorld()` once at the start. It resets the player and inventory, removes non-player
entities, disables mob spawning, drops, daylight, weather changes and random ticks, sets noon
and clear skies, warms up held items and starts recording with game audio. Each replay starts
at (0.5, -60, 0.5) facing south. The builds share a session and world. Reset any blocks,
scores or persistent pack data your test changes. Use `game.tools.action_sequence` for timed
inputs. A checkpoint reads state first and then captures a frame, blocks and log entries.
These reads take time, so allow movement to settle where timing matters.

A checkpoint name must be unique and contain 1 to 48 letters, digits, underscores or hyphens.
The optional second argument accepts the following fields.

| Field | Meaning |
| --- | --- |
| `blocks` | Up to 32 loaded positions as `{ x, y, z }`. Compare block IDs and permutation states. |
| `positionTolerance` | Maximum Euclidean distance in blocks for player and entity positions. Defaults to zero. |
| `imageThreshold` | Maximum image difference from 0 to 1. Defaults to zero. |

The checkpoint pack reads the player, riding type and nearby entities together. It counts
non-player entities within 32 blocks and rejects more than 256. The Bridge reads inventory
separately. Matching uses type and position
with a one-to-one assignment. Rotation, dimension, riding type, inventory and content errors
compare exactly. The visual score averages absolute channel changes across 8×8 pixel cells,
weighted by Rec. 709 luminance coefficients. It can miss small details. Use block and inventory
checks for changes whose gameplay meaning is independent of their size on screen.

## Build and test from source

From the [repository](https://github.com/RedEagleStudios/bedrock-mcp) root, run the following commands.

```sh
cargo build --locked -p bedrock-mcp -j4
cd packages/client
npm ci
BEDROCK_MCP_BIN=../../target/debug/bedrock-mcp npm run build
npm test
```

The build reads every page of `tools/list` with the official MCP SDK and generates tool argument
types in the ignored `src/generated.ts`. Rebuild after changing a tool. Tests use a simulated MCP
server and FFmpeg. They need no game.

## Run the marker example from source

Build the Bridge with `bun install --frozen-lockfile && rgl run build` in `mc/bridge`. Supply an
empty flat world template with seed 42, grass at Y = -61, and cheats enabled. Use two dedicated
Linux test profiles, one per possible attempt. Keep the game stopped and run one client at a
time. Each profile root contains two files.

- `shared-path` holds the absolute path of the profile's Shared `com.mojang` directory.
- `start-server` is an executable that configures this profile's environment and runs
  `exec bedrock-mcp`. Its launcher must use that same profile. Linux headless runs need gamescope.

Use unused profiles only. The runner writes options, pack copies and a throwaway world named
`Scenario`. It refuses linked or populated world and development pack directories. It copies
the Bridge and bundled checkpoint pack into the test world only. Make sure the test account
uses the same settings, development packs and worlds as Shared. A separate account folder
with default options can leave automation disabled. The runner enables unencrypted WebSockets
for local automation and file logging in the disposable profile. It disables clouds, learning
prompts and tips, sets FOV to 60 and render distance to 96 blocks. Frames and clips must be 1280×720.

From this directory, pass a new output directory, template, exported Bridge folder and both
profile roots. Use fresh profiles and an unused output path each time.

```sh
node --import tsx examples/run.ts "$OUT" "$TEMPLATE" "$BRIDGE" "$FIRST" "$SECOND"
```

The [marker test](https://github.com/RedEagleStudios/bedrock-mcp/blob/main/packages/client/examples/marker.test.ts) expects an empty checkpoint followed by a changed
block at `marker`. Base places gold and head places diamond. Both play the same sound
to check the audio track. Set `CONTROL=1` to run base as head.
The example exits with 0 for pass, 1 for regression and 2 for a neutral result.

## Read results and supply hosts

`run(test, options)` takes a repository label, two refs, an output directory, a ledger path and
a lease factory. See [the example](https://github.com/RedEagleStudios/bedrock-mcp/blob/main/packages/client/examples/run.ts). Each lease supplies an isolated host with
exported base and head pack folders. Their manifest UUIDs must match. The runner uses
`game_reload` before each replay. For a remote server, prepare the disposable profile there
with `prepareWorld`, omit `host.profile`, use server-side pack paths and provide
`pull(remote, local)` for recordings. If a dedicated launcher already started Minecraft and
left it at the main menu, pass `menu: { pid, world }` with the expected process ID and the
throwaway world's folder ID. The runner checks the process ID and leaves the world on
success. The lease must stop the host, including when a test fails.

The factory receives an attempt index and a budget of USD 0.50 per attempt. Enforce that cap and
a shutdown deadline at the host provider. Allocate only in `start`. Make `stop` safe after a
partial start and return the actual cost. It runs even after a setup error. Shutdown failure
stops retries. Supply a different host on retry.

Each attempt writes one JSON line to the ledger. A failed setup, missing audio, rejected capture
or unclean baseline gets one retry and then a neutral result. With `noise: true`, a second base
replay identifies flaky checkpoints. They appear in orange and do not count toward regressions.
The per-attempt directory contains state JSON, PNGs, individual recordings, `report.json` and
`comparison.mp4`. The red labels show changed checkpoints. Audio mixes both recordings. Only
state and screenshot comparisons determine regressions. Keep artifacts outside source control.
