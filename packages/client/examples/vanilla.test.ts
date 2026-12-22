import { test, expect } from "@redeaglestudios/bedrock-mcp-test";
test("ride a pig", async ({ player, world }) => {
  const pig = await world.spawn("minecraft:pig", [0, -60, 3]);
  await player.equip("minecraft:saddle");
  await player.interact(pig);
  await player.interact(pig);
  await expect(player).toBeRiding(pig);
  await player.hold("forward", { seconds: 2 });
  await player.dismount();
  await expect(player).not.toBeRiding(pig);
});
test("pick up an item", async ({ world, player, tools }) => {
  await player.give("minecraft:apple");
  await expect(player).toHaveItem("minecraft:apple");
  await tools.item_drop({ quantity: 1 });
  await expect(player).not.toHaveItem("minecraft:apple");
  await player.moveTo([0.5, -60, 3.5]);
  await expect(player).toHaveItem("minecraft:apple");
});
test("place a block", async ({ world, player }) => {
  await player.equip("minecraft:gold_block");
  await player.place([0, -61, 3]);
  await expect(world.block([0, -60, 3])).toHaveBlock("minecraft:gold_block");
});
