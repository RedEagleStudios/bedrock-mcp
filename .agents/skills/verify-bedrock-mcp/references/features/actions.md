# Actions and sequences

## Sub-features

| Behavior | Tools |
| --- | --- |
| Use, place or drop held items | `item_use`, `item_use_on`, `item_drop` |
| Break and place blocks | `block_break`, `block_place` |
| Move manually or navigate to a destination | `movement_set` |
| Interact, strike or fight a target | `entity_interact`, `attack`, `fight` |
| Prepare a nearby target | `entity_spawn` |
| Schedule steps, observe progress and cancel | `action_sequence`, `sequence_status`, `sequence_stop` |

## How to get to it (user POV)

- Equip a block on the hotbar and aim at a reachable surface. Place and break a block.
- Approach a nearby mob and interact with it. Use a separate combat target.

## Driving it with bedrock-mcp

- Use `await player.hold("forward", {seconds: 0.4})` in a Playwright test. Check the result with `await expect(player).toBeNear([0.5, -60, 2], 1)`.
- Use `movement_set {"forward":1,"duration_ms":400}` and compare player positions. Check `target_get {}` before `block_break {}` and inspect the block afterward.
- Run `action_sequence {"steps":[{"action":"hotbar_select","args":{"slot":1}}]}` and check the selected stack.
- Repeat a longer sequence with `background:true`. Pass its run_id to `sequence_status` and `sequence_stop`. Check final step results and released inputs.

## Gotchas

- Sequences accept 1–64 steps. Check each result even when the request succeeds.
- Reach, obstruction and held items affect interactions. Confirm changes through events or readback.
