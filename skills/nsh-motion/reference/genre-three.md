# Genre: 3D product and hero shots

3D earns its cost when shape matters: a device, a package, a logo with depth, a surface that explains a function.
Use it for one hero shot of 3 to 8 s, not for a whole video. The API is in `reference/three.md`.

## Start

A `<Scene3D>` sized to the frame, one `<Mesh>` (a geometry or a glTF `src`), one key `<Light>` plus an ambient
one, and a camera from `orbit` or `turntable`. Put titles in 2D on top: `projectToScreen` gives the frame position
of a world point for a label.

## Camera

| Shot | Camera | Length |
|---|---|---|
| Hero reveal | `turntable(frame(), 240, { radius: 4, height: 1 })`, a quarter to a half turn | 4 to 8 s |
| Orbit around detail | `orbit(frame(), { radius: 3, height: 0.6, speed: 0.01 })` | 3 to 6 s |
| Push in | Fixed `target`, `position` interpolated 10 to 20% closer | 2 to 4 s |

- Ease every camera move. A turntable at constant speed reads as a screensaver; drive its frame argument through
  `interpolate` with `Easing.inOut(Easing.cubic)`.
- Keep the camera above the subject's middle (height 0.3 to 1.2 for a unit-sized model) and the field of view between
  30 and 50 degrees.
- Turn the subject less than you think: 90 to 180 degrees in a shot shows form without making the viewer dizzy.

## Light and material

- A key light from front-left and above (`directional`, intensity 2 to 3), and a weak `ambient` (0.2 to 0.4).
- `environment="studio"` for products, `"sunset"` or `"night"` for mood.
- Pick one material preset from `materials`: `matte` or `plastic` for most products, `chrome` and `gold` only
  when reflections are the point, `glass` sparingly.
- Match `background` to the style's `palette.ground` so the shot joins the 2D scenes around it.

## Craft

- 3D text with `Text3D` suits a 1 to 3 word title; body text stays 2D.
- `antialias={2}` for previews and stills; use `4` for the final render of thin edges.
- Frames match byte for byte on one machine at any worker count, not across machines (see `reference/three.md`).
  Compare 3D renders with `diff --threshold 0.98`, not with hashes.
