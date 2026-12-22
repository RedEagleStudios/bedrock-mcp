import { expect } from "@playwright/test";
import { PNG } from "pngjs";
import { z } from "zod";
import { Entity } from "./actors.js";
import { xyz, type Position } from "./schema.js";
import type { Game } from "./game.js";
export type Rect = { x: number; y: number; width: number; height: number };
const rect = z.object({
  x: z.number(),
  y: z.number(),
  width: z.number(),
  height: z.number(),
});
const nodes = z.array(
  z.object({
    screen: z.string(),
    controls: z
      .array(
        z.object({
          name: z.string(),
          kind: z.string().optional(),
          text: z.string().nullable().optional(),
          shown: z.boolean().optional(),
          rect: z.tuple([z.number(), z.number(), z.number(), z.number()]),
        }),
      )
      .optional(),
  }),
);
export type Panel =
  "pause" | "inventory" | "settings" | "chat" | "chest" | "furnace" | "trade";
const aliases: Record<Panel, RegExp> = {
  pause: /pause|resume game/i,
  inventory: /inventory|crafting|creative/i,
  chat: /chat/i,
  settings: /settings|options/i,
  chest: /chest|container/i,
  furnace: /furnace/i,
  trade: /trading|trade/i,
};
function clip(r: Rect, width: number, height: number) {
  const x = Math.floor(r.x),
    y = Math.floor(r.y),
    w = Math.ceil(r.width),
    h = Math.ceil(r.height);
  if (!(
    x >= 0 &&
    y >= 0 &&
    w > 0 &&
    h > 0 &&
    x + w <= width &&
    y + h <= height
  ))
    throw Error("Region outside image " + JSON.stringify(r));
  return { x, y, width: w, height: h };
}
export function crop(data: Buffer, area: Rect, mask: Rect[] = []) {
  const full = PNG.sync.read(data);
  const r = clip(area, full.width, full.height);
  const region = new PNG({ width: r.width, height: r.height });
  PNG.bitblt(full, region, r.x, r.y, r.width, r.height, 0, 0);
  for (const m of mask) {
    const b = clip(m, r.width, r.height);
    for (let y = b.y; y < b.y + b.height; y++)
      region.data.fill(
        0,
        4 * (y * r.width + b.x),
        4 * (y * r.width + b.x + b.width),
      );
  }
  return PNG.sync.write(region);
}
export function pixels(bytes: Buffer) {
  const { data } = PNG.sync.read(bytes);
  const levels: number[] = [];
  let missing = 0;
  const lin = (n: number) =>
    n <= 10 ? n / 3294.6 : ((n / 255 + 0.055) / 1.055) ** 2.4;
  for (let i = 0; i < data.length; i += 4) {
    if (!data[i + 3]) continue;
    const [r, g, b] = [data[i], data[i + 1], data[i + 2]];
    if (r > 235 && g < 25 && b > 235) missing++;
    levels.push(0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b));
  }
  levels.sort((a, b) => a - b);
  const ratio =
    (levels[Math.floor(levels.length * 0.95)] + 0.05) /
    (levels[Math.floor(levels.length * 0.05)] + 0.05);
  return { ratio, missing };
}
export class Region {
  constructor(
    readonly game: Game,
    readonly locate: () => Promise<Rect | undefined>,
  ) {}
  async bounds() {
    let result: Rect | undefined;
    await expect
      .poll(async () => (result = await this.locate()), {
        message: "Find a visible UI region",
      })
      .toBeDefined();
    return result!;
  }
  async png(mask: Rect[] = []) {
    const bounds = await this.bounds();
    return crop(
      (await this.game.tools.frame_capture({ max_width: 1280 })).images[0],
      bounds,
      mask,
    );
  }
  async hover() {
    await this.point(false);
  }
  async click() {
    await this.point(true);
  }
  private async point(click: boolean) {
    const { x, y, width, height } = await this.bounds();
    await this.game.tools.input_send({
      pointer: [Math.round(x + width / 2), Math.round(y + height / 2)],
      press: click ? ["MouseLeft"] : [],
    });
  }
}
export class Screen extends Region {
  constructor(game: Game) {
    super(game, async () => ({ x: 0, y: 0, width: 1280, height: 720 }));
  }
  region(rect: Rect) {
    return new Region(this.game, async () => rect);
  }
  private async tree() {
    try {
      return nodes.parse(
        (await this.game.tools.ui_tree({ view: "controls" })).data.screens,
      );
    } catch (e) {
      if (String(e).includes("ui_tree failed")) return [];
      throw e;
    }
  }
  private async text() {
    const { data } = await this.game.tools.frame_capture({
      inline: false,
      ocr: true,
    });
    return z
      .object({ lines: z.array(rect.extend({ text: z.string() })) })
      .parse(data.ocr).lines;
  }
  getByText(text: string) {
    return this.element("text", text);
  }
  getByName(name: string) {
    return this.element("name", name);
  }
  private element(by: "text" | "name", value: string) {
    return new Region(this.game, async () => {
      const match = (s?: string | null) =>
        s?.trim().toLowerCase() === value.trim().toLowerCase();
      for (const screen of await this.tree()) {
        const node = screen.controls?.find(
          (n) => n.shown !== false && match(n[by]),
        );
        if (node) {
          const [x, y, width, height] = node.rect;
          return { x, y, width, height };
        }
      }
      if (by === "text")
        return (await this.text()).find((line) => match(line.text));
    });
  }
  async names() {
    const tree = await this.tree();
    const names = tree.map((s) => s.screen);
    // The settings page can share its URL with other menus. Read its
    // heading without treating the Settings button on Pause as a title.
    if (
      tree.some((s) =>
        s.controls?.some(
          (c) =>
            c.shown !== false &&
            c.kind === "text" &&
            c.rect[1] < 70 &&
            c.text?.trim().toLowerCase() === "settings",
        ),
      )
    )
      names.push("settings");
    // HUD key hints can include the name of an unopened screen.
    if (names.length && !names.some((n) => n.includes("hbui/"))) return names;
    return [...names, ...(await this.text()).map((l) => l.text)];
  }
  private async ready() {
    await expect
      .poll(
        async () => {
          const tree = await this.tree();
          return !tree.length || tree.some((s) => s.screen === "hud_screen");
        },
        { message: "Return to the game before opening a panel" },
      )
      .toBe(true);
  }
  matches(names: string[], name: string) {
    return names.some((s) =>
      Object.hasOwn(aliases, name)
        ? aliases[name as Panel].test(s)
        : s === name,
    );
  }
  async open(panel: "chest" | "furnace", target: Position): Promise<void>;
  async open(panel: "trade", target: Entity): Promise<void>;
  async open(panel: "pause" | "inventory" | "settings" | "chat"): Promise<void>;
  async open(panel: Panel, target?: Position | Entity) {
    const tools = this.game.tools;
    if (panel !== "settings") await this.ready();
    if (target instanceof Entity)
      await tools.entity_interact({
        entity_id: (await target.resolve()).id,
        approach: true,
      });
    else if (target) await tools.item_use_on({ location: xyz(target) });
    else if (panel === "settings") {
      if (!this.matches(await this.names(), "pause")) await this.open("pause");
      await tools.ui_click({ text: "Settings", exact: true });
    } else
      await tools.input_send({
        press: [
          panel === "pause"
            ? "Escape"
            : panel === "inventory"
              ? "KeyE"
              : "KeyT",
        ],
      });
    await expect
      .poll(async () => this.matches(await this.names(), panel), {
        message: "Open " + panel,
        timeout: 10000,
      })
      .toBe(true);
  }
  async close() {
    const before = await this.names();
    await this.game.tools.input_send({ press: ["Escape"] });
    // Settings returns through a transient loading screen to Pause.
    // Wait for the parent panel so a following input cannot hit the transition.
    await expect
      .poll(
        async () => {
          const after = await this.names();
          if (this.matches(before, "settings"))
            return this.matches(after, "pause") || after.includes("hud_screen");
          if (before.some((name) => name.endsWith("_screen")))
            return after.includes("hud_screen");
          return after.join("\n") !== before.join("\n");
        },
        { message: "Close the current panel", timeout: 10000 },
      )
      .toBe(true);
  }
}
