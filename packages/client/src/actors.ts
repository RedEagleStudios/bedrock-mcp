import { expect } from "@playwright/test";
import { type Game } from "./game.js";
import type { Arguments } from "./client.js";
import { xyz, type Position } from "./schema.js";
import type { Point } from "./compare.js";
export type Selector = {
  type: string;
  name?: string;
  id?: string;
  near?: Position;
  radius?: number;
};
export function distance(a: Point, b: Point) {
  return Math.hypot(a.x - b.x, a.y - b.y, a.z - b.z);
}
function id(value: string) {
  if (!/^[a-z0-9_.:-]+$/i.test(value))
    throw Error("Invalid identifier " + value);
  return value;
}
function check<T extends { confirmed: boolean }>(result: T, action: string) {
  if (!result.confirmed)
    throw Error(action + " was not confirmed. " + JSON.stringify(result));
  return result;
}
export class Entity {
  constructor(
    readonly game: Game,
    readonly selector: Selector,
  ) {}
  async read() {
    const s = this.selector;
    const { data } = await this.game.tools.entities_list({
      type: s.type,
      limit: 256,
      radius: s.radius ?? 32,
    });
    if (data.total > data.entities.length)
      throw Error("Narrow the selector to at most 256 entities");
    return data.entities.find(
      (e) =>
        (!s.id || e.id === s.id) &&
        (!s.name || e.name === s.name) &&
        (!s.near || distance(e.location, xyz(s.near)) <= (s.radius ?? 2)),
    );
  }
  async resolve() {
    let value: Awaited<ReturnType<Entity["read"]>>;
    await expect
      .poll(async () => (value = await this.read()), {
        message: "Find " + JSON.stringify(this.selector),
      })
      .toBeDefined();
    return value!;
  }
  async inventory() {
    return contents(this.game, { entity_id: (await this.resolve()).id });
  }
}
async function contents(game: Game, args: Arguments["container_get"]) {
  const slots = [];
  let offset = 0;
  for (let n = 0; n < 64; n++) {
    const { data } = await game.tools.container_get({ ...args, offset });
    slots.push(...data.slots);
    if (data.next == null) return slots;
    if (data.next <= offset) break;
    offset = data.next;
  }
  throw Error("Invalid or oversized container");
}
export class Block {
  constructor(
    readonly game: Game,
    readonly position: Position,
  ) {}
  async read() {
    return (
      await this.game.tools.block_inspect({ location: xyz(this.position) })
    ).data;
  }
  async inventory() {
    return contents(this.game, { location: xyz(this.position) });
  }
  async put(slot: number, item: string, count = 1) {
    return this.game.command(
      "replaceitem block " +
        this.position.join(" ") +
        " slot.container " +
        slot +
        " " +
        id(item) +
        " " +
        count,
    );
  }
}
export class World {
  constructor(readonly game: Game) {}
  command(text: string) {
    return this.game.command(text);
  }
  entity(selector: string | Selector) {
    return new Entity(
      this.game,
      typeof selector === "string" ? { type: selector } : selector,
    );
  }
  block(position: Position) {
    return new Block(this.game, position);
  }
  async spawn(type: string, position: Position) {
    const before = (
      await this.game.tools.entities_list({ type, limit: 256 })
    ).data.entities.map((e) => e.id);
    check(
      (await this.game.tools.entity_spawn({ type, position: xyz(position) }))
        .data,
      "Spawn " + type,
    );
    let created: string | undefined;
    await expect
      .poll(
        async () =>
          (created = (
            await this.game.tools.entities_list({ type, limit: 256 })
          ).data.entities.find(
            (e) =>
              !before.includes(e.id) && distance(e.location, xyz(position)) < 3,
          )?.id),
        { message: "Spawn " + type + " at " + position },
      )
      .toBeDefined();
    return this.entity({ type, id: created });
  }
  fill(a: Position, b: Position, type: string) {
    return this.command(
      "fill " + a.join(" ") + " " + b.join(" ") + " " + id(type),
    );
  }
  setBlock(p: Position, type: string) {
    return this.command("setblock " + p.join(" ") + " " + id(type));
  }
  time(value: string | number) {
    return this.command("time set " + value);
  }
  weather(value: "rain" | "clear" | "thunder") {
    return this.command("weather " + value);
  }
  async drops() {
    return (await this.game.state()).entities
      .filter((e) => e.drop)
      .map((e) => ({ ...e.drop!, location: e.location }));
  }
  rejoin() {
    return this.game.rejoin();
  }
  async updateToHead({ reopen = false } = {}) {
    if (this.game.config.mode !== "update")
      throw Error('Use test.use({mode:"update"}) with --base and --head');
    await this.game.reload();
    if (reopen) await this.rejoin();
  }
}
export class Player {
  constructor(readonly game: Game) {}
  get tools() {
    return this.game.tools;
  }
  async read() {
    return (await this.tools.player_get()).data;
  }
  async inventory() {
    return (await this.tools.inventory_get()).data.slots;
  }
  async mount() {
    const { player } = await this.game.state();
    return player.mountId ? { id: player.mountId, type: player.riding } : null;
  }
  async moveTo(p: Position) {
    return check(
      (await this.tools.movement_set({ to: xyz(p) })).data,
      "Walk to " + p,
    );
  }
  async lookAt(target: Entity | Position) {
    await this.tools.look_at(
      target instanceof Entity
        ? { entity_id: (await target.resolve()).id }
        : { position: xyz(target) },
    );
  }
  async hold(
    key: "forward" | "back" | "left" | "right" | "jump" | "sneak" | "sprint",
    { seconds }: { seconds: number },
  ) {
    const duration_ms = Math.round(seconds * 1000);
    if (!(duration_ms > 0 && duration_ms <= 60000))
      throw Error("Hold for up to 60 seconds");
    const args = {
      forward: { forward: 1 },
      back: { forward: -1 },
      left: { strafe: -1 },
      right: { strafe: 1 },
      jump: { jump: true },
      sneak: { sneak: true },
      sprint: { sprint: true, forward: 1 },
    }[key];
    const { data } = await this.tools.action_sequence({
      steps: [{ action: "movement_set", args: { ...args, duration_ms } }],
      blocking_limit_ms: duration_ms + 10000,
      verbose: true,
      warm_up: false,
    });
    if (
      (Array.isArray(data.failed_steps) && data.failed_steps.length) ||
      data.stopped ||
      data.state === "running"
    )
      throw Error("Hold " + key + " failed " + JSON.stringify(data));
  }
  jump(seconds = 0.2) {
    return this.hold("jump", { seconds });
  }
  sneak(seconds = 0.25) {
    return this.hold("sneak", { seconds });
  }
  async dismount() {
    await this.sneak();
    await expect.poll(() => this.mount()).toBeNull();
  }
  async use() {
    return check((await this.tools.item_use()).data, "Use item");
  }
  async attack(target: Entity) {
    return check(
      (
        await this.tools.attack({
          entity_id: (await target.resolve()).id,
          approach: true,
        })
      ).data,
      "Attack",
    );
  }
  async interact(target: Entity) {
    const entity_id = (await target.resolve()).id;
    const { data } = await this.tools.entity_interact({
      entity_id,
      approach: true,
    });
    if (!data.confirmed && (await this.mount())?.id !== entity_id)
      check(data, "Interact with " + entity_id);
  }
  async sit(target: Entity) {
    await this.interact(target);
    await expect
      .poll(async () => (await this.mount())?.id)
      .toBe((await target.resolve()).id);
  }
  async place(
    against: Position,
    face: Arguments["block_place"]["face"] = "up",
  ) {
    return check(
      (await this.tools.block_place({ location: xyz(against), face })).data,
      "Place against " + against,
    );
  }
  async break(position: Position) {
    return check(
      (await this.tools.block_break({ location: xyz(position) })).data,
      "Break " + position,
    );
  }
  give(type: string, count = 1) {
    return this.game.command("give @s " + id(type) + " " + count);
  }
  equip(
    type: string,
    slot:
      | "weapon.mainhand"
      | "weapon.offhand"
      | "armor.head"
      | "armor.chest"
      | "armor.legs"
      | "armor.feet" = "weapon.mainhand",
  ) {
    return this.game.command(
      "replaceitem entity @s slot." + slot + " 0 " + id(type),
    );
  }
  async select(slot: number) {
    await this.tools.hotbar_select({ slot });
  }
  gamemode(mode: "survival" | "creative" | "adventure") {
    return this.game.command("gamemode " + mode + " @s");
  }
}
