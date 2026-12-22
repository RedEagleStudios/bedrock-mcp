import { z } from "zod";
export const point = z.object({ x: z.number(), y: z.number(), z: z.number() });
export type Position = readonly [number, number, number];
export function xyz([x, y, z]: Position) {
  return point.parse({ x, y, z });
}
export const item = z
  .object({ slot: z.number(), id: z.string(), amount: z.number() })
  .loose();
export const inventory = z.object({ slots: z.array(item) }).loose();
export const actor = z.object({
  id: z.string(),
  type: z.string(),
  location: point,
  name: z.string().nullish(),
  health: z.object({ current: z.number(), max: z.number() }).nullish(),
});
const action = z
  .object({
    confirmed: z.boolean(),
    reason: z.object({ class: z.string(), detail: z.string() }).nullish(),
  })
  .loose();
export const schemas = {
  camera_frame: z.object({
    source: z.string(),
    notes: z.array(z.string()),
    shots: z.array(
      z.object({
        angle: z.string(),
        facing: z.enum(["held", "block_state", "player", "unverified"]),
        measurement: z.enum(["pixels", "projection"]).optional(),
        front_symmetry: z.number().nullish(),
        path: z.string(),
        fill: z.number().nullable(),
        cut_off: z.boolean().nullable(),
        blocked: z.boolean().nullable(),
        notes: z.array(z.string()),
      }).loose(),
    ),
  }),
  player_get: z
    .object({
      location: point,
      health: z.object({ current: z.number(), max: z.number() }).nullable(),
      yaw: z.number(),
      pitch: z.number(),
    })
    .loose(),
  block_inspect: z
    .object({
      id: z.string(),
      states: z.record(
        z.string(),
        z.union([z.string(), z.number(), z.boolean()]),
      ),
      air: z.boolean().optional(),
    })
    .loose(),
  inventory_get: inventory,
  container_get: inventory.extend({ next: z.number().nullish() }),
  entities_list: z
    .object({ entities: z.array(actor), total: z.number() })
    .loose(),
  command_execute: z
    .object({ ok: z.boolean(), status_message: z.string().nullish() })
    .loose(),
  content_log_read: z
    .object({
      entries: z.array(z.object({ message: z.string() })),
      cursor: z.string(),
      dropped: z.number().optional(),
    })
    .loose(),
  game_status: z
    .object({ running: z.boolean(), pid: z.number().nullish() })
    .loose(),
  game_launch: z
    .object({ pid: z.number(), already_running: z.boolean() })
    .loose(),
  world_open: z
    .object({
      waited: z
        .object({
          detail: z
            .object({ source: z.string().optional() })
            .loose()
            .optional(),
        })
        .loose()
        .optional(),
    })
    .loose(),
  game_reload: z.object({ world_back: z.boolean() }).loose(),
  entity_interact: action,
  attack: action,
  item_use: action,
  block_place: action,
  block_break: action,
  movement_set: action,
  entity_spawn: action,
};
export const snapshot = z.object({
  player: z.object({
    location: point,
    yaw: z.number(),
    pitch: z.number(),
    dimension: z.string(),
    riding: z.string().nullable(),
    mountId: z.string().nullable(),
  }),
  entities: z.array(
    z.object({
      type: z.string(),
      location: point,
      drop: z.object({ id: z.string(), amount: z.number() }).nullable(),
    }),
  ),
});
