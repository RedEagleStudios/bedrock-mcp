# Pack installation and reload

## Sub-features

| Behavior | Tools |
| --- | --- |
| Check bundled pack versions and install with approval | `packs_install` |
| Replace a closed world’s selected pack lists | `world_packs_set` |
| Inspect global resources and install a skin pack | `packs_global`, `skin_install` |
| Copy edits and reload the open world | `game_reload` |

## How to get to it (user POV)

- Inspect Settings → Global Resources and the test world’s Behavior Packs and Resource Packs.
- Open Dressing Room to check installed skins.

## Driving it with bedrock-mcp

- Run a test with `--base base --head head` and `test.use({mode: "update"})`. Prepare the save, call `await world.updateToHead({reopen: true})` and check the same blocks again.
- Use `packs_install {"check":true}` for the inventory and `packs_global {}` for active and available lists.
- With approval and the game stopped, use `world_packs_set {"world":"Demo","behavior":["Demo BP"]}`. Reopen and check the active list.
- Change a visible value, run `game_reload {"packs":["Demo BP"]}`, then compare the object and new content log entries.

## Gotchas

- Each supplied list replaces the full list. Preserve existing selections.
- Reload targets matching development packs. It cannot attach new packs.
- Bundled packs require an exported build. Installation and world activation are separate decisions.
