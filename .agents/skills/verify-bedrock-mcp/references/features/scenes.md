# Repeatable scenes

## Sub-features

| Behavior | Tools |
| --- | --- |
| Save a named location and restore selected conditions | `scene_save`, `scene_reset` |

## How to get to it (user POV)

- Stand at a recognizable landmark and note facing, dimension and inventory.
- Walk away before restoring the scene.

## Driving it with bedrock-mcp

- Use `test.use({time: "noon", weather: "clear", spawnPoint: [0.5, -60, 0.5]})` to set the starting scene for each test.
- Run `scene_save {"name":"start"}`. Compare `player_get {}` before moving and after `scene_reset {"spot":"start"}`.
- Reopen the same world and repeat the reset. Check position and facing.

## Gotchas

- Spots belong to a world folder. Saving the same name overwrites it.
- A spot stores pose and dimension. Inventory and environment changes require explicit reset options.
- Use either spot or teleport. Commands require cheats.
