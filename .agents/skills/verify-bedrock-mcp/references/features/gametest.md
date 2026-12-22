# GameTest and dedicated servers

## Sub-features

| Behavior | Tools |
| --- | --- |
| Manage simulated players | `gametest_spawn`, `gametest_list`, `gametest_remove` |
| Start registered tests in the open world | `gametest_run` |
| Collect dedicated server results and check pack loading | `gametest_server`, `bds_check` |

## How to get to it (user POV)

- Enable cheats and Beta APIs in the disposable test world with registered tests.
- For server checks select a local Bedrock Dedicated Server installation and scratch pack.

## Driving it with bedrock-mcp

- With the simulation pack active, use `gametest_spawn {"name":"Bob"}`, `gametest_list {}` and `gametest_remove {"name":"Bob"}`. Confirm absence on the next list.
- Use `gametest_run {}` and inspect structures and result messages.
- Run `bds_check {"packs":["Demo BP"]}` and `gametest_server {"packs":["Demo BP"]}` with a configured server. Check pack errors, test counts and individual failures across shards.

## Gotchas

- Registered tests in the open world do not require the simulation pack. Starting a suite gives no pass verdict.
- Dedicated runs use scratch worlds or copies. Compare results per run before combining totals.
