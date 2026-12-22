import { setTimeout as wait } from "node:timers/promises";
import type { Tools } from "./client.js";

// Fresh profiles can open windowed and show an optional sign-in screen.
export async function prepareMenu(
  tools: Pick<Tools, "frame_capture" | "input_send" | "ui_click">,
) {
  const capture = () => tools.frame_capture({ inline: false, ocr: true });
  let frame = await capture();
  const size = () => frame.data.size as [number, number];
  if (size()[0] === 1280 && size()[1] < 720) {
    await tools.input_send({ press: ["F11"] });
    for (let i = 0; i < 8 && size()[1] !== 720; i++) {
      await wait(500);
      frame = await capture();
    }
  }
  if (size()[0] !== 1280 || size()[1] !== 720)
    throw Error("Expected a 1280×720 game window");
  const ocr = frame.data.ocr as { lines?: { text: string }[] } | undefined;
  if (
    ocr?.lines?.some(({ text }) => text.trim().toLowerCase() === "maybe later")
  ) {
    await tools.ui_click({ text: "Maybe Later", exact: true, max_scrolls: 0 });
    await wait(1500);
  }
}
