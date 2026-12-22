import { test, expect } from "../dist/index.js";
test("simulated", async ({ world }) => {
  await expect(world).toMatchBase("block state", { blocks: [[0, 0, 0]] });
});
