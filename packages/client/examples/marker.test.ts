import { test, expect } from "@redeaglestudios/bedrock-mcp-test";
test("place a marker", async ({ world }) => {
  const position = [0, -59, 4] as const;
  const block = world.block(position);
  if (!(await block.read()).air)
    await world.setBlock(position, "minecraft:air");
  await expect(block).toHaveBlock("minecraft:air");
  await expect(world).toMatchBase("empty", { blocks: [position] });
  await world.command("function marker");
  await world.command("playsound random.orb @s ~ ~ ~ 1 1");
  await expect(block).not.toHaveBlock("minecraft:air");
  await expect(world).toMatchBase("marker", { blocks: [position] });
});
