import { setTimeout as wait } from "node:timers/promises";
import type { Tools } from "./client.js";

// Fresh profiles can open windowed and show an optional sign-in screen.
export async function ensureSize(
  tools: Pick<Tools, "frame_capture" | "input_send" | "ui_click">,
) {
  const capture = () => tools.frame_capture({ max_width: 1280, ocr: true });
  let frame = await capture();
  const size = () => [
    frame.images[0].readUInt32BE(16),
    frame.images[0].readUInt32BE(20),
  ];
  for (
    let attempt = 0;
    attempt < 2 && size()[0] === 1280 && size()[1] < 720;
    attempt++
  ) {
    if (!attempt) await wait(3000);
    await tools.input_send({ press: ["F11"] });
    for (let i = 0; i < 5 && size()[1] !== 720; i++) {
      await wait(500);
      frame = await capture();
    }
  }
  if (size()[0] !== 1280 || size()[1] !== 720)
    throw Error("Expected 1280×720, observed " + size().join("×"));
  return frame;
}

export async function prepareMenu(
  tools: Pick<Tools, "frame_capture" | "input_send" | "ui_click">,
) {
  const frame = await ensureSize(tools);
  const ocr = frame.data.ocr as { lines?: { text: string }[] } | undefined;
  if (
    ocr?.lines?.some(({ text }) => text.trim().toLowerCase() === "maybe later")
  ) {
    await tools.ui_click({ text: "Maybe Later", exact: true, max_scrolls: 0 });
    await wait(1500);
  }
}
