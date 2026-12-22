# Camera, recording and performance

## Sub-features

| Behavior | Tools |
| --- | --- |
| Capture pixels and read the session timeline | `frame_capture`, `timeline_read` |
| Record and analyze video | `video_start`, `video_stop`, `video_analyze` |
| Read perspective, switch views, play a path or track a vehicle | `camera_get`, `camera_set`, `camera_play` |
| Frame a subject, check coverage and follow motion | `camera_frame` |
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

## Subject framing

- In a cheats world without Bridge, run `camera_frame {"entity":"horse"}`. Check front, three_quarter and side against the PNGs. Expect 45–75% fill, no clipping and a clear centre ray.
- Repeat with `{"player":true}`, a flower pot at `{"block":[0,64,0]}`, a door with `"to":[0,65,0]` and a wide build. Try a tight room and inspect adjustment notes. Check `frame_capture` after success and failure for restored player view.
- Between `video_start` and `video_stop`, run `camera_frame {"entity":"horse","angles":["side"],"follow_seconds":8}` on a walking horse. Watch for jumps or clipping during turns.
- Repeat three times with different starting yaws. For each horse, chicken, wolf and iron golem, capture an independent head-on reference before turning the same animal. Compare eyes, muzzle and feet in every front still. Check the original rotation and absence of temporary tags after success and a blocked set.
- Set `hold: false` or use a mounted subject. Verify `facing: "unverified"`, degree labels and no pose changes. Repeat during combat. Flying dragons can turn during a set and need degree labels.
- Rotate a furnace, chest, door, stair and item frame. Omit `yaw`, check `facing: "block_state"`, then move around a plain block and check the player-facing side.
- Follow [the framing sample](../../../../../mc/framing/README.md) to check image-based correction on a model twice its collision height. Compare the returned pixel measurement with the PNG.

## Vehicle tracking

- Follow the driving instructions in [the framing sample](../../../../../mc/framing/README.md). Repeat beside an identical vehicle. Check selection by name, tag and inferred mount. Ambiguous mounts should need a narrower selection.
- Check `game_status.camera.tracking` during movement and after a stop. Inspect the source, notes, speed, sample count and camera error. Verify automatic reset at timeout and explicit release after an error.
- Include a right-angle turn at 15 blocks per second. Decode each frame, bound the coloured vehicle, wheels and rider, and record edge contact, centre distance divided by frame width and the largest change in centre between adjacent frames. Check that the subject stays whole and within 15% of frame width from centre.
- Repeat real steering with a saddled horse, a boat on ice and a powered minecart. Check that the rails constrain the minecart and the player can still steer the other mounts.

## Clean captures and multipart blocks

- While a background sequence holds input, check the on-screen lock notice, then take a still and record a clip. Verify the notice is absent from both files, returns during continued input and F9 still stops the sequence. Repeat with a test-package screenshot.
- Immediately after connecting, check the connection line has faded in the saved shot. Check an exterior angle, first_person and an exterior angle with hide_hud false. Confirm the HUD resets after failure.
- Select one end of a bed, a double chest, a door and a large fern. Repeat from the other part. Verify the inferred bounds, then pass explicit corners. Check the visible centre on the [sample bench](../../../../../mc/framing/README.md).
