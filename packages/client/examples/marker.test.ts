import { test } from "@redeaglestudios/bedrock-mcp-test";

export default test("place a marker", async ({ game }) => {
  await game.sterileWorld();
  const check = {
    blocks: [{ x: 0, y: -59, z: 4 }],
    imageThreshold: 0.005,
    positionTolerance: 0.05,
  };
  const block = await game.tools.block_inspect({ location: check.blocks[0] });
  if (!block.data.air) await game.command("setblock 0 -59 4 air");
  await game.wait(1000);
  await game.checkpoint("empty", check);
  await game.command("function marker");
  await game.command("playsound random.orb @s ~ ~ ~ 1 1");
  await game.wait(1000);
  await game.checkpoint("marker", check);
});
