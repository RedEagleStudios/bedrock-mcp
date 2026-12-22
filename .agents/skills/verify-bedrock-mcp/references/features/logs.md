# Content and debug logs

## Sub-features

| Behavior | Tools |
| --- | --- |
| Read and filter new content errors | `content_log_read` |
| Inspect and change debug log filters | `log_levels_get`, `log_levels_set` |

## How to get to it (user POV)

- Enable content logging in Creator settings. Load a test pack containing a known invalid entry.
- Inspect the content log and the debug log after restart.

## Driving it with bedrock-mcp

- Use `await expect(game).toHaveNoContentErrors()` after the action. Read `await game.logs()` to inspect errors from this pass.
- Take a baseline with `content_log_read {}`. Reload, then pass the cursor as since and set wait_ms to 2000. Check the file and severity.
- With Minecraft closed, save `log_levels_get {}`, run `log_levels_set {"spec":"all=warn"}` and read back. Restore the saved filter after testing.

## Gotchas

- Automatic reads prefer the live content capability and can fall back to a file. Cursors identify the source.
- Debug filters apply on launch. Named areas share the most verbose selected level.
