import { expect as base, test } from "@playwright/test";
import {
  type Player,
  type World,
  type Entity,
  type Block,
  distance,
} from "./actors.js";
import { type Game, type CheckpointOptions } from "./game.js";
import { Region, Screen, pixels } from "./screen.js";
import { xyz, type Position } from "./schema.js";
type Context = { isNot: boolean };
async function retry<T>(
  context: Context,
  expected: unknown,
  read: () => Promise<T>,
  matches: (v: T) => boolean,
) {
  let last: unknown,
    pass = false,
    readFailed = false;
  try {
    await base
      .poll(async () => {
        readFailed = true;
        const value = await read();
        last = value;
        pass = matches(value);
        readFailed = false;
        return pass;
      })
      .toBe(!context.isNot);
  } catch (error) {
    if (readFailed || last === undefined) throw error;
  }
  return {
    pass,
    actual: last,
    expected,
    message: () =>
      "Expected " +
      (context.isNot ? "not " : "") +
      JSON.stringify(expected) +
      "; actual (last state read) " +
      JSON.stringify(last),
  };
}
export const expect = base.extend({
  async toBeRiding(player: Player, target: Entity) {
    const wanted = (await target.resolve()).id;
    return retry(
      this,
      { mount: wanted },
      () => player.mount(),
      (m) => m?.id === wanted,
    );
  },
  async toHaveItem(subject: Player | Block | Entity, id: string, count = 1) {
    return retry(
      this,
      { id, count },
      () => subject.inventory(),
      (items) =>
        items.filter((s) => s.id === id).reduce((n, s) => n + s.amount, 0) >=
        count,
    );
  },
  async toHaveBlock(block: Block, id: string) {
    return retry(
      this,
      id,
      () => block.read(),
      (v) => v.id === id,
    );
  },
  async toExist(entity: Entity) {
    return retry(
      this,
      entity.selector,
      async () => (await entity.read()) ?? null,
      (v) => v !== null,
    );
  },
  async toBeNear(actor: Player | Entity, p: Position, radius = 1) {
    return retry(
      this,
      { p, radius },
      async () => (await actor.read()) ?? null,
      (v) => !!v && distance(v.location, xyz(p)) <= radius,
    );
  },
  async toHaveHealth(actor: Player | Entity, health: number) {
    return retry(
      this,
      health,
      async () => (await actor.read()) ?? null,
      (v) => v?.health?.current === health,
    );
  },
  async toHaveNoContentErrors(game: Game) {
    return retry(
      this,
      [],
      () => game.logs(),
      (v) => !v.length,
    );
  },
  async toBeVisible(region: Region) {
    return retry(
      this,
      "visible",
      async () => (await region.locate()) ?? null,
      (v) => !!v,
    );
  },
  async toBeOpen(screen: Screen, name: string) {
    return retry(
      this,
      name,
      () => screen.names(),
      (names) => screen.matches(names, name),
    );
  },
  async toHaveContrast(region: Region, ratio: number) {
    return retry(
      this,
      ratio,
      async () => pixels(await region.png()).ratio,
      (v) => v >= ratio,
    );
  },
  async toHaveNoMissingTextures(region: Region) {
    return retry(
      this,
      0,
      async () => pixels(await region.png()).missing,
      (v) => v === 0,
    );
  },
  async toMatchBase(
    world: World | Region,
    name: string,
    options?: CheckpointOptions,
  ) {
    if (this.isNot) throw Error("Negated baseline checkpoints are unsupported");
    await test.step(name, () =>
      world.game.checkpoint(
        name,
        options,
        world instanceof Region ? world : undefined,
      ),
    );
    return { pass: true, message: () => name };
  },
});
