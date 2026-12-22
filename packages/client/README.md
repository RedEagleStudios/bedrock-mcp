# Playwright Test for Minecraft Bedrock

## One-minute start

Use Node 22 or later, an installed bedrock-mcp 0.5.0 on PATH and a working Linux
mcbe-gdk-linux installation. Start the game once through your launcher, then quit.
The local host needs gamescope, bubblewrap, rsync, GNU coreutils, FFmpeg with
drawtext and ffprobe. Keep several GB free. Use an ESM project.
Use a game build supported by the installed server. Set `BEDROCK_TEST_GAME_DIR`
to a clean game directory to test a different installation. The launcher copies
that directory into its disposable profile. If setup skips twice, check the
World selection attachment and the JSONL error before trusting the results.

```sh
npm init -y
npm pkg set type=module
npm install -D @redeaglestudios/bedrock-mcp-test@0.5.0
```

Save this as `blocks.test.ts`.

```ts
import { test, expect } from "@redeaglestudios/bedrock-mcp-test";

test("place a block", async ({ player, world }) => {
  await player.equip("minecraft:gold_block");
  await player.place([0, -61, 3]);
  await expect(world.block([0, -60, 3])).toHaveBlock("minecraft:gold_block");
});
```

```sh
npx bedrock-mcp-test run blocks.test.ts
npx playwright show-report
```

Each test launches a dedicated game with a disposable profile, generates a seed 42
flat world with cheats and grass at Y = −61, installs the Bridge and checkpoint scripts
inside that world, clears mobs and inventory, sets noon and clear weather, warms up
held items and records game audio. The creative player starts at [0.5, -60, 0.5]
looking south (+Z). Coordinates are numeric tuples [x, y, z]. Use integer block positions and decimal actor positions. Both fill corners are inclusive. Slots start at zero. Run trusted
tests and packs only. On a shared PC, use the lock shared by every game client,
for example `flock "$GAME_LOCK" npx bedrock-mcp-test run blocks.test.ts`.

## Examples

```ts
import { test, expect } from "@redeaglestudios/bedrock-mcp-test";

test("ride a pig", async ({ player, world }) => {
  const pig = await world.spawn("minecraft:pig", [0, -60, 3]);
  await player.equip("minecraft:saddle");
  await player.interact(pig);
  await player.sit(pig);
  await expect(player).toBeRiding(pig);
  await player.hold("forward", { seconds: 2 });
  await player.dismount();
});

test("pick up an item", async ({ player, tools }) => {
  await player.give("minecraft:apple");
  await expect(player).toHaveItem("minecraft:apple");
  await tools.item_drop({ quantity: 1 });
  await expect(player).not.toHaveItem("minecraft:apple");
  await player.moveTo([0.5, -60, 3.5]);
  await expect(player).toHaveItem("minecraft:apple");
});
```

Use a separate file for comparisons. The [example exports](https://github.com/RedEagleStudios/bedrock-mcp/tree/main/packages/client/examples)
contain two packs with the same UUID. Their marker function places gold or diamond.

```ts
import { test, expect } from "@redeaglestudios/bedrock-mcp-test";

test("marker", async ({ world }) => {
  const position = [0, -59, 4] as const;
  const block = world.block(position);
  if (!(await block.read()).air) await world.setBlock(position, "minecraft:air");
  await expect(block).toHaveBlock("minecraft:air");
  await expect(world).toMatchBase("empty", { blocks: [position] });
  await world.command("function marker");
  await world.command("playsound random.orb @s ~ ~ ~ 1 1");
  await expect(block).not.toHaveBlock("minecraft:air");
  await expect(world).toMatchBase("marker", { blocks: [position] });
});
```

`npx bedrock-mcp-test run marker.test.ts --base base --head head` runs the same
body three times in one game, as Playwright steps named base, repeat and head.
Reset blocks and persistent pack data your test changes. A difference between
the two baselines marks that checkpoint flaky. Other changed checkpoints fail
the test. The HTML report includes screenshots, state, pixel differences and
side-by-side video. Setup failures trigger one fresh lease, then skip the test.
The JSONL reporter records attempts in bedrock-runs.jsonl. Plain tests can use
`--head` alone. Repeat a flag for each exported behavior or resource pack.

## Upgrade a saved world

Use both flags and `test.use({ mode: "update" })` in a dedicated test file.
The body runs once. The save, handles and player survive the pack change.

```ts
import { test, expect } from "@redeaglestudios/bedrock-mcp-test";
test.use({ mode: "update" });
test("keep chest contents", async ({ world }) => {
  const chest = world.block([1, -60, 2]);
  await world.setBlock(chest.position, "minecraft:chest");
  await chest.put(0, "minecraft:apple", 3);
  await world.updateToHead({ reopen: true });
  await expect(chest).toHaveItem("minecraft:apple", 3);
});
```

## API

| Fixture | Methods |
| --- | --- |
| world | spawn(type, position), entity(type or {type, name?, id?, near?, radius?}), block(position), setBlock(position, type), fill(from, to, type), command(text), time(value), weather(value), drops(), rejoin(), updateToHead({reopen?}) |
| Entity | read(), resolve(), inventory(). Reads resolve the selector each time. |
| Block | read(), inventory(), put(slot, item, count?) |
| player | read(), lookAt(entity or position), moveTo(position), hold(direction, {seconds}), jump(seconds?), sneak(seconds?), use(), attack(entity), interact(entity), sit(entity), dismount(), mount(), place(against, face?), break(position), give(item, count?), equip(item, slot?), select(slot), inventory(), gamemode(mode) |
| game | command(text), reload(packs?), logs(), state(), tools |
| tools | Generated MCP calls such as tools.player_get() or tools.block_inspect({location:{x,y,z}}), returning data and images |
| expect | toExist(), toHaveBlock(id), toHaveItem(id, minimum?), toBeRiding(entity), toBeNear(position, radius?), toHaveHealth(value), toHaveNoContentErrors(), toMatchBase(name, {blocks?, positionTolerance?, imageThreshold?}), expect.poll(callback) |

Use namespaced item and block IDs. Use `expect.poll(() => world.drops())` for
nearby dropped stacks before pickup, or assert the item in player inventory
afterward. `player.gamemode("survival")` enables normal mining drops.
Use `test.use({ clean: false, warmUp: false, record: false })` to opt out.
Override `spawnPoint`, `time`, `weather`, `gamerules` or `noise` individually.

### UI checks

```ts
test("pause menu", async ({ screen }) => {
  await screen.open("pause");
  const resume = screen.getByText("Resume Game");
  await expect(resume).toBeVisible();
  await resume.hover();
  await expect(resume).toHaveContrast(2);
  await expect(screen.region({ x: 0, y: 0, width: 320, height: 180 }))
    .toMatchBase("corner", { mask: [{ x: 0, y: 0, width: 40, height: 20 }] });
  await resume.click();
});
```

| Fixture | Methods |
| --- | --- |
| screen | open("inventory" or "pause" or "settings" or "chat"), open("chest" or "furnace", position), open("trade", entity), close(), names(), getByText(label), getByName(name), region(rect) |
| Screen, region or lazy element | png(mask?), bounds(), hover(), click() |
| expect | toBeOpen(name) on screens, toBeVisible(), toHaveContrast(ratio), toHaveNoMissingTextures(), toMatchBase(name, {mask?, imageThreshold?}) on regions |

Use screen pixels at 1280 × 720. Masks are relative to the crop. Text uses
exact case-insensitive matches, with English OCR when the control tree is
unavailable. Names require a readable UI tree. Some slots and custom controls
have no label or name. Use a region for those. A chest or furnace must be within
reach. Trading requires a willing trader within reach. Keep it still while aiming. Screen recognition depends on the
game build, layout, input bindings and language. Contrast compares the 5th and
95th percentiles of luminance. The texture check flags bright magenta pixels,
including intentional ones. Neither check understands what the artwork means.

### Configuration and results

Save project defaults in `bedrock.config.ts`.

```ts
import { defineConfig } from "@redeaglestudios/bedrock-mcp-test";

export default defineConfig({
  testDir: "./tests",
  expect: { timeout: 8000 },
  use: {
    spawnPoint: [0.5, -60, 0.5],
    gamerules: { doMobSpawning: false },
    // Map a resource pack header UUID to one of its subpack folder names.
    subpacks: {},
  },
});
```

Use `test.use` for file or suite overrides. The runner uses one worker. Put
repeatable setup inside the test body. Playwright hooks run once around the
whole test. `mode: "single"` runs just one pass, `mode: "compare"` is the
default, and `mode: "update"` starts on base for an in-place upgrade.
`noise: false` skips the second base pass. Without a base, checkpoints
only attach evidence. Assertions retry using Playwright's expect timeout.
Checkpoints compare after the final pass. The report includes the underlying
state and the largest changed fraction in an 80 × 80 pixel tile. The default
`imageThreshold` is 0.15. Positions must match exactly unless you specify
`positionTolerance` in blocks. World checkpoints inspect the listed blocks,
the player, inventory, content errors and up to 256 nearby entities within
32 blocks. Region checkpoints compare pixels only.

For a dedicated remote host, set `use.host.lease(attempt, budget)` in the config.
Return a `Lease` with `start()` and `stop()`. Start returns a `Host` with
`server` (MCP stdio parameters or transport), `gpu` (host label), `base` and
`head` (pack paths on that host). Supply `pull(remote, local)` for recordings
and optionally `menu: {pid, world}` for a game your lease already launched.
The host prepares a disposable profile and world. Use `flatWorld(directory)`
and `prepareWorld({shared, template, bridge, base})` on that host, with the
embedded Bridge files from `bedrock-mcp bridge-files`. The fixture calls
`stop()` on success, failure and partial startup. Return `{cost}` from stop.
Enforce the budget and an independent shutdown deadline at the provider.
Each attempt gets half of `costCap` (default and maximum 1 per test).
Use a fresh host for the retry. The default local launcher supports Linux.
For other platforms supply a dedicated lease.

For direct MCP calls, use `const client = await connect()` and close it in a
`finally` block with `await client.close()`. Tool arguments come from the server
at package build time. The client checks its server version on connection.
Fixture reads validate their state at runtime. Tools without a specialized
reply schema expose JSON data and an array of image buffers.

### Subject screenshots

Use `const { data, images } = await game.frame({ entity: "horse" })` in a
cheats world. Each `data.shots[i]` labels `images[i]` with the angle, projected
fill and obstruction check. The default set covers front, three-quarter and
side views. For a single view pass `angles: ["top"]`. No Bridge pack is needed.

Use the returned `angle` and `facing` on each shot. An unverified view has
a degree label. Pass `hold: false` for combat, mounted mobs and other scenes
where posing would interfere. For a custom mob, check `measurement` to see
whether the server measured visible pixels or projected bounds.

### Driving shots

Use `await game.track({ entity: "horse", ridden: true, mode: "chase" }, drive)`
where `drive` is an async callback that sends input during the recording. The
helper releases the camera when the callback returns or throws. For a custom
vehicle, pass its namespaced type and a unique tag or name. Supply `size` for
the combined model including the rider. Tracking times out after 30 seconds
unless you set `seconds`.
