# Camera, recording and performance

## Sub-features

| Behavior | Tools |
| --- | --- |
| Capture pixels and read the session timeline | `frame_capture`, `timeline_read` |
| Record and analyze video | `video_start`, `video_stop`, `video_analyze` |
| Read perspective, switch views and play a camera path | `camera_get`, `camera_set`, `camera_play` |
| Inspect capabilities, player animation and frame timing | `unstable_status`, `player_render_get`, `perf_get` |

## How to get to it (user POV)

- Stand in a lit area. Switch perspectives, walk and make a recognizable game sound.
- Inspect the resulting clip from before the action through the stable end state.

## Driving it with bedrock-mcp

- Use `await expect(world).toMatchBase("after action")` in a comparison test. Open the Playwright HTML report for the diff and video with sound.
- Check `unstable_status {}` and `frame_capture {}`. Run `video_start {"audio":true}`, perform the action and call `video_stop {}`.
- Use the returned path with `video_analyze`. Compare `timeline_read {}` with playback. Check audio stream presence and listen for the trigger.
- Run `camera_set {"perspective":"third_person_back"}` and check `camera_get {}`. After a free camera path use `camera_play {"release":true}` and restore the initial view.
- Compare `player_render_get {}` during motion with `perf_get {}` frame timings.

## Gotchas

- Linux captures the game stream. Windows records default output, so isolate other audio.
- Video can succeed without sound. Check notes and reject silent evidence.
- Free camera needs cheats. Stalls can repeat frames.
