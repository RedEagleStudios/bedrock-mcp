# Framing sample

The two packs define one inert mob, `sample:marker`. Its collision box is 0.5 blocks wide and 0.75 high. Its pink body is 1 block wide and 1.5 high. Two dark eyes and a yellow nose distinguish the front from the back. All geometry and texture data were drawn for this fixture.

Enable both packs in a disposable flat world with cheats. Stand at least six blocks away from an open spot, summon the marker there, then run `camera_frame {"entity":"sample:marker"}`. Leave `size` out. Check that the first wide view detects the marker against the background, the returned stills have `measurement: "pixels"`, and both eyes appear in front. Compare with a run using `size: [1,1.5,1]`.

These packs are only for manual tests. The server never installs them.

## Driving and tracking

The same packs include an original one-seat vehicle, `sample:cart`. It uses `minecraft:input_ground_controlled`. On an open flat surface, summon one, tag it with `tag @e[type=sample:cart,c=1] add driver` and mount it with `ride @s start_riding @e[tag=driver,c=1] teleport_rider`.

Start `camera_play {"track":{"entity":"sample:cart","tag":"driver","ridden":true,"mode":"chase","size":[1.7,2.4,2.9]}}`. The size includes the seated player. Start recording, hold forward, turn the mouse, release forward and accelerate again. Stop recording and call `camera_play {"release":true}`. Repeat with `alongside`, `front` and `trackside`. The last camera stays in one place, so the subject shrinks as it drives away. Keep that position in loaded chunks.

The player-relative control override keeps steering independent of the camera. Release resets the control scheme to the game default. Reapply any previous custom scheme afterwards.

## Block framing

Place the original pink bench with `setblock 0 64 0 sample:bench` above solid ground. Its seat spans 24 model units and extends eight units beyond one edge of the block. Run `camera_frame {"block":[0,64,0],"angles":["three_quarter"]}`. Check the outer legs and backrest against the picture centre. Compare with the same call using `"size":[1,1,1]` to frame only the occupied cube.
