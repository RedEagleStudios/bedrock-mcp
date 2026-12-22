import { strict as assert } from "node:assert";
import { test } from "node:test";
import { prepareMenu } from "../src/menu.js";

test("fullscreens a short window and dismisses only the exact optional sign-in prompt", async () => {
  let height = 668;
  let text = "Maybe later";
  const calls: unknown[] = [];
  const run = () =>
    prepareMenu({
      async frame_capture() {
        return {
          data: { size: [1280, height], ocr: { lines: [{ text }] } },
          images: [],
        };
      },
      async input_send(args) {
        calls.push(args);
        height = 720;
        return { data: {}, images: [] };
      },
      async ui_click(args) {
        calls.push(args);
        return { data: {}, images: [] };
      },
    });
  await run();
  text = "Maybe later today";
  await run();
  assert.deepEqual(calls, [
    { press: ["F11"] },
    { text: "Maybe Later", exact: true, max_scrolls: 0 },
  ]);
});
