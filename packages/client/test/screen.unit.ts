import { test } from "node:test";
import { strict as assert } from "node:assert";
import { PNG } from "pngjs";
import { crop, pixels } from "../src/screen.js";
import { imageDistance } from "../src/compare.js";
test("masks use coordinates relative to the crop and preserve contrast", () => {
  const png = new PNG({ width: 200, height: 120 });
  png.data.fill(255);
  const a = PNG.sync.write(png);
  for (let y = 0; y < 40; y++)
    for (let x = 40; x < 120; x++) {
      const i = (y * png.width + x) * 4;
      png.data[i + 1] = 0;
    }
  const b = PNG.sync.write(png);
  const box = { x: 40, y: 0, width: 80, height: 80 };
  assert.equal(pixels(crop(b, box)).missing, 3200);
  assert(pixels(crop(b, box)).ratio > 3);
  const mask = [{ x: 0, y: 0, width: 80, height: 40 }];
  assert.equal(imageDistance(crop(a, box, mask), crop(b, box, mask)), 0);
  assert.equal(imageDistance(crop(a, box), crop(b, box)), 0.5);
  assert.throws(() => crop(a, { ...box, x: -1 }));
});
