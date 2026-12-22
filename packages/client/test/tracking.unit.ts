import { strict as assert } from "node:assert";
import { test } from "node:test";
import { Game } from "../src/game.js";

test("tracking releases the camera even when driving fails", async () => {
  const calls: unknown[] = [];
  const game: Game = Object.assign(Object.create(Game.prototype), {
    tools: {
      async camera_play(args: unknown) {
        calls.push(args);
      },
    },
  });
  const track = { entity: "horse", mode: "chase", ridden: true } as const;
  await assert.rejects(
    game.track(track, async () => {
      calls.push("drive");
      throw new Error("lost input");
    }),
    /lost input/,
  );
  assert.deepEqual(calls, [{ track }, "drive", { release: true }]);
});
