import { test, expect } from "../dist/index.js";
if (process.env.SIMULATION === "update") {
  test.use({ mode: "update" });
  test("upgrade the same world", async ({ world }) => {
    const block = world.block([0, 0, 0]);
    await expect(block).toHaveBlock("gold");
    await world.updateToHead({ reopen: true });
    await expect(block).toHaveBlock("diamond");
  });
} else {
  test("simulated", async ({ world }) => {
    await expect(world).toMatchBase("block state", { blocks: [[0, 0, 0]] });
  });
}
