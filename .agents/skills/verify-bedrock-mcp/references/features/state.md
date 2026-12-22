# Player, entity and world state

## Sub-features

| Behavior | Tools |
| --- | --- |
| Inspect and adjust player state and selected slot | `player_get`, `player_set`, `inventory_get`, `hotbar_select` |
| Aim and compare the crosshair with a ray | `look_at`, `target_get`, `raycast` |
| Find entities and inspect identity, components and properties | `entities_list`, `entity_inspect`, `entity_components_get`, `entity_properties_get` |
| Read blocks, storage and individual stacks | `block_inspect`, `container_get`, `item_inspect` |
| Inspect world metadata, scores and saved properties | `world_info`, `scoreboard_get`, `dynamic_properties_get` |

## How to get to it (user POV)

- Stand beside a chest and a passive mob. Open inventory and compare the selected stack with the hotbar.
- Aim at the chest, then at the mob.

## Driving it with bedrock-mcp

- Use `await player.inventory()` and `await world.block([0, -60, 2]).inventory()` to read the player and a chest. Check a stack with `await expect(player).toHaveItem("minecraft:apple")`.
- Read `player_get {}` and `inventory_get {}`. Run `hotbar_select {"slot":1}` and compare the highlighted slot with the next read.
- Use `entities_list {"radius":12}` and pass a returned id to `entity_inspect`. Compare `target_get {}` with `raycast {}`.
- Pass the chest coordinates as `location` to `block_inspect` and `container_get`. Compare stacks with the open chest.

## Gotchas

- Native and Bridge coverage differs by field. Record source and notes for each read.
- Entity ids can expire on despawn. Repeat discovery after reloading.
- An empty page and an unavailable capability have different meanings.
