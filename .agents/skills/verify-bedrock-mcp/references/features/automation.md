# WebSocket, Bridge and events

## Sub-features

| Behavior | Tools |
| --- | --- |
| Connect and inspect the automation session | `automation_connect`, `automation_status` |
| Send a command or a chat message | `command_execute`, `chat_send` |
| Discover and manage event subscriptions | `events_list`, `event_subscribe`, `event_unsubscribe` |
| Page through events or wait for a condition | `events_read`, `wait_until` |

## How to get to it (user POV)

- Enter a cheats-enabled local world. Open chat and check that commands are available.
- For the optional structured reads, inspect the world’s active behavior packs.

## Driving it with bedrock-mcp

- The Playwright game fixture connects automatically. Use `await world.command("time set noon")` to check the connection.
- Run `wait_until {"condition":"in_world","timeout_ms":15000}` with screen reads available. Use `automation_connect {}`, then `automation_status {}`.
- Run `command_execute {"command":"time query daytime"}`. Compare player read sources with and without an approved Bridge installation.
- Choose a name from `events_list {}`. Pass it in `names` to `event_subscribe`, trigger the event and call `events_read {"wait_ms":2000}`. Resume with the cursor and unsubscribe the same names.

## Gotchas

- A fresh launch prepares WebSocket settings. External launches can need a settings change and restart.
- Trust only the local address requested by this session. Recheck connectivity after changing worlds.
- Bridge requires separate consent for installation and activation. Check notes for missing sources.
