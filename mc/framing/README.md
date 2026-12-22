# Framing sample

The two packs define one inert mob, `sample:marker`. Its collision box is 0.5 blocks wide and 0.75 high. Its pink body is 1 block wide and 1.5 high. Two dark eyes and a yellow nose distinguish the front from the back. All geometry and texture data were drawn for this fixture.

Enable both packs in a disposable flat world with cheats. Stand at least six blocks away from an open spot, summon the marker there, then run `camera_frame {"entity":"sample:marker"}`. Leave `size` out. Check that the first wide view detects the marker against the background, the returned stills have `measurement: "pixels"`, and both eyes appear in front. Compare with a run using `size: [1,1.5,1]`.

These packs are only for manual tests. The server never installs them.
