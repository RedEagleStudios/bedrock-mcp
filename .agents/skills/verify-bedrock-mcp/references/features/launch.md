# Launch, worlds and shutdown

## Sub-features

| Behavior | Tools |
| --- | --- |
| Start or attach and inspect session state | `game_launch`, `game_status` |
| Identify local saves and enter or leave | `worlds_list`, `world_open`, `world_leave` |
| Join an owned dedicated server | `server_join` |
| Stop the client or exercise explicit crash handling | `game_stop`, `game_crash` |

## How to get to it (user POV)

- Start Minecraft and open Play → Worlds. Pick the disposable save. Use Save & Quit to return.
- For multiplayer use only a dedicated test server you control.

## Driving it with bedrock-mcp

- Run `npx bedrock-mcp-test run blocks.test.ts` for a dedicated local game and flat world. See the [client setup](../../../../../packages/client/README.md) for prerequisites.
- Run `worlds_list {}`, `game_launch {"headless":true}` on Linux and `game_status {}`. Check the selected process and menu.
- Use `world_open {"name":"Demo"}`, wait for gameplay, then `world_leave {}`. Confirm the menu before `game_stop {}`.
- For the server path use `server_join {"address":"127.0.0.1:19132"}` and verify the destination.

## Gotchas

- Headless starts require gamescope. Attach leaves the existing display unchanged.
- Use folder ids for duplicate names. Leave other clients untouched.
- Crash injection requires explicit approval and an isolated process. Unsaved progress can be lost.
