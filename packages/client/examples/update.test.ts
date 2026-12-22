import { test, expect } from "@redeaglestudios/bedrock-mcp-test";

test.use({ mode: "update" });
test("preserve chest contents through an upgrade", async ({
  world,
  player,
}) => {
  const chest = world.block([1, -60, 2]);
  await world.setBlock(chest.position, "minecraft:chest");
  await chest.put(0, "minecraft:apple", 3);
  await expect(chest).toHaveItem("minecraft:apple", 3);
  await world.command("function marker");
  const marker = world.block([0, -59, 4]);
  await expect(marker).toHaveBlock("minecraft:gold_block");
  await world.updateToHead({ reopen: true });
  await expect(chest).toHaveItem("minecraft:apple", 3);
  await world.command("function marker");
  await expect(marker).toHaveBlock("minecraft:diamond_block");
  await world.setBlock([0, -60, 2], "minecraft:dirt");
  await player.gamemode("survival");
  await player.break([0, -60, 2]);
  await expect
    .poll(async () =>
      [...(await player.inventory()), ...(await world.drops())].map(
        (item) => item.id,
      ),
    )
    .toContain("minecraft:dirt");
});
