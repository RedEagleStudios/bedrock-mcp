# Menus, HUD and input

## Sub-features

| Behavior | Tools |
| --- | --- |
| Read screen controls and click visible labels | `ui_tree`, `ui_click` |
| Send keyboard, mouse or text input | `input_send` |
| Check HUD text and chat | `hud_get` |

## How to get to it (user POV)

- Open pause, move to Settings and back, then resume play.
- Open chat and dismiss it without sending.

## Driving it with bedrock-mcp

- Use `await screen.open("pause")` and `await expect(screen.getByText("Resume Game")).toBeVisible()` with the English UI.
- Use `input_send {"press":["Escape"]}` and `ui_tree {}`. Compare labels and rectangles with `frame_capture {"ocr":true}`.
- Use `ui_click {"text":"Resume Game","exact":true}` on an English pause menu. Verify gameplay and read `hud_get {}`.
- After held input, send `input_send {"release_all":true}`.

## Gotchas

- Localized labels and duplicate text affect matching. Limit the search region.
- Control trees require the unstable capability. Check the current stack and view before reusing coordinates.
- HUD text can disappear between frames.
