# Three: 3D scenes

Scene3D renders one picture per frame with the nsh-motion-3d crate: on the CPU rasterizer under `--renderer cpu`, and on wgpu under the GPU painter, which draws the picture's texture without copying it. Either way the same scene gives the same bytes at any painter count on one machine; the GPU and CPU pictures are close but not byte-identical. Across machines, the platform's sin, cos and pow can differ in the last bit (in Rust and in the JS engine that builds the transforms), so frames are not promised to match byte for byte between machines. Children are declarative. A child registers its pose into the scene when the scene paints, and its props are read then, so an expression such as `args={[0.2 + frame() / 10]}` animates. The scene's `width` and `height` are read once, at mount.

## Exports

| Export | Signature | Purpose |
|---|---|---|
| `Scene3D` | `({ width, height, camera, background?, environment?, shadows?, antialias?, toneMapping?, exposure?, fog?, bloom?, children })` | One picture of its children, `width` by `height` points, drawn at the output's pixel scale. `camera` is a `Camera3D` or an accessor. While the next frame's picture is being made, the last one stays. |
| `Mesh` | `({ geometry \| src, args?, position?, rotation?, scale?, material?, castShadow?, receiveShadow? })` | A primitive geometry, or a glTF model from `src`. Rotation is in degrees. |
| `Group3D` | `({ position?, rotation?, scale?, children })` | Places its children under one transform. |
| `Light` | `({ type, color?, intensity?, position?, target?, angle? })` | `directional`, `point`, `spot` (cone `angle` in degrees) or `ambient`. Point and spot lights use inverse-square attenuation (`intensity / distance²`), so at 3 to 5 units away use `intensity` around `12` to `25` for visible colored rim and fill reflections on metals. |
| `Surface3D` | `({ fn, u?, v?, steps?, colorBy?, material?, position?, rotation?, scale? })` | A parametric surface: `fn(u, v)` returns `[x, y, z]` over `u` and `v` ranges. |
| `Line3D` | `({ points, width?, color?, position?, rotation?, scale? })` | A flat ribbon of `width` through `points`, at least two, that faces the camera. Joints are mitred, so a sharp turn keeps the ribbon's width. |
| `Text3D` | `({ children, size?, depth?, fontFamily?, fontWeight?, align?, position?, rotation?, scale?, material? })` | The string as extruded outlines. `children` is one string on one line. `size` is the em size, `depth` the extrusion. |
| `projectToScreen` | `(point, { camera, width, height }) => { x, y, depth }` | Where a world point lands on a frame of this size, for labels. `depth` is NaN behind the camera. |
| `orbit` | `(frame, { radius, height, speed, start?, target? }) => Camera3D` | A camera circling `target` at `speed` radians per frame, from `start` radians (0 by default). |
| `turntable` | `(frame, durationInFrames, { radius?, height? }) => Camera3D` | A camera making one full turn in `durationInFrames`. |
| `materials` | `Record<"chrome" \| "gold" \| "plastic" \| "matte" \| "glass", Material3D>` | Presets to pass as `material`. |

Types: `Vec3`, `Camera3D` (`position`, `target`, `up?`, `fov?` in degrees, `near?`, `far?`), `Material3D` (`color`, `metalness`, `roughness`, `clearcoat`, `clearcoatRoughness`, `emissive`, `emissiveIntensity`, `opacity`, `wireframe`, `flatShading`, `map`, `shadowCatcher`), `Geometry`, `Environment3D`, `ToneMapping3D`, `Fog3D`, `Bloom3D`, `ShadowFlags3D`, `ScreenPoint`.

`Surface3D` and `Text3D` take `castShadow` and `receiveShadow` too.

Geometries and their `args`, in order, with defaults:

- `box`: `[width, height, depth]`, all 1.
- `roundedBox`: `[width, height, depth, radius]`, radius 0.15 (at most half the smallest side).
- `sphere`: `[radius]`, 1.
- `torus`: `[majorRadius, tubeRadius]`, 1 and 0.35.
- `plane`: `[width, height]`, 1 and 1.
- `cylinder`: `[radius, height]`, 0.5 and 1.
- `cone`: `[radius, height]`, 0.5 and 1.
- `capsule`: `[radius, length]`, 0.4 and 1.
- `icosahedron`: `[radius, detail]`, 1 and 0; detail is a whole number from 0 to 4.
- `torusKnot`: `[majorRadius, tubeRadius, p, q, tubeThickness]`, 1, 0.4, 2, 3 and 0.12; `p` and `q` are whole numbers from 1 to 512.

A camera whose view direction is parallel to its `up` uses a fallback up vector (Z, or X when the view runs along Z), so a camera straight above the scene renders.

Environments: `studio`, `sunset`, `night`, `none`. `antialias` is 1, 2 or 4 samples per axis.

## Look

- `toneMapping`: `"aces"` (the default, Stephen Hill RRT+ODT AP1 filmic matrix), `"neutral"` (Khronos PBR Neutral, which keeps hue and saturation of colours below about 0.76) or `"linear"` (clamps, so an unlit emissive `#ff6633` draws as `#ff6633`). `exposure` (1 by default, above 0) multiplies the light before tone mapping.
- `environment`: `"studio"` uses a dark studio room with angled rectangular softboxes, roughness-convolved IBL and multi-scattering GGX so metals keep deep dark troughs and sharp specular ribbons; `"sunset"`, `"night"` and `"none"` are also built in.
- `material.clearcoat` (0 to 1, default 0) and `material.clearcoatRoughness` (0 to 1, default 0.08) add a glossy dielectric coat over matte, ceramic or lacquered surfaces.
- `fog`: `{ type: "linear", near, far, color? }` or `{ type: "exp2", density, color? }`, by distance from the camera; `color` is white by default. Fog is mixed into the light before exposure and tone mapping, so its colour goes through them too. A shadow catcher is not fogged.
- `bloom`: `{ threshold?, intensity?, radius? }`, 1, 0.6 and 0.02 by default. Light above `threshold` (after exposure) uses hue-preserving soft-knee extraction and a 33-tap Gaussian where `radius` is a fraction of the viewport height (keep `radius` around `0.015` to `0.04` for smooth halos), added before tone mapping; the glow reaches transparent pixels. `material.emissiveIntensity` multiplies `emissive`, to push a surface past the threshold.
- `material.shadowCatcher` (an opacity from 0 to 1) makes a surface that draws only the shadows falling on it, in black at that opacity, and is clear where lit. It needs `shadows`. It casts no shadow and is drawn with the transparent surfaces.
- `castShadow={false}` keeps an object out of the shadow map; `receiveShadow={false}` lights it as if unshadowed.

## Limits

- Scenes are painted on the CPU. A 1080p scene with five objects and shadows takes about 30 ms on a 16-core machine; more objects, larger surfaces or `antialias={4}` cost more.
- One shadow map, 2048 texels square, for the first directional light, with 3x3 filtering.
- `material.map` takes a PNG base colour. A glTF model keeps its base colour, metalness, roughness and emissive factors, but its textures are ignored; `material`, when given, replaces all of them. A glTF primitive without normals gets flat normals.
- A scene description is at most 8 MiB (about 3 Surface3D grids of 256 steps). The store keeps the 128 most recent descriptions up to 64 MiB; a scene in the tree stays stored while it is drawn, even when hidden.
- Wireframe and transparent materials do not cast shadows. The shadow map is fitted around the casters and any shadow catchers, so a large catcher lowers the shadow resolution.
- Bloom on the GPU blurs in 32-bit float textures and on the CPU in f32; the pictures match to about 48 dB, not byte for byte.
- In a live preview `Scene3D` draws an empty box: the picture needs the renderer.
- `Text3D` uses the registered font named by `fontFamily`, or the bundled Inter (Regular, SemiBold and Bold, chosen by `fontWeight`). Any other name fails the render.
- Text3D glyph outlines come from the font file, which is the same on every machine, but the platform's font engine may differ in the last digit of a control point. A character the font has no glyph for fails the render, and so does a line break: join mixed text into one string, such as {`Score ${score}`}.
- Across machines, frames are not promised bit-identical (see the first paragraph); on one machine they are.
- Errors fail the render and name the component, such as `Mesh: unknown geometry "blob"`.

## Snippets

A turntable product:

```tsx
import { mount } from "nsh";
import { AbsoluteFill, Composition, Light, Mesh, Scene3D, materials, turntable, useCurrentFrame } from "nsh-motion";

function Product() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1120" }}>
      <Scene3D
        width={1920}
        height={1080}
        camera={() => turntable(frame(), 150, { radius: 5, height: 1.4 })}
        environment="studio"
        shadows
        antialias={2}
      >
        <Light type="directional" intensity={2.2} position={[3, 6, 4]} />
        <Mesh geometry="roundedBox" args={[1.6, 1.6, 1.6, 0.3]} rotation={() => [0, frame() * 1.2, 0]} material={materials.chrome} />
      </Scene3D>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="product" width={1920} height={1080} fps={30} durationInFrames={150} component={Product} />);
```

Extruded text with a label placed by `projectToScreen`:

```tsx
import { mount, Text, View } from "nsh";
import { AbsoluteFill, Camera3D, Composition, Group3D, Light, Scene3D, Text3D, materials, projectToScreen, useCurrentFrame } from "nsh-motion";

const camera: Camera3D = { position: [0, 0.8, 7], target: [0, 0, 0], fov: 35 };
const anchor = projectToScreen([0, 1.6, 0], { camera, width: 1920, height: 1080 });

function Lettering() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1120" }}>
      <Scene3D width={1920} height={1080} camera={camera} environment="sunset" shadows antialias={2}>
        <Light type="directional" intensity={2.4} position={[-3, 5, 3]} />
        <Group3D rotation={() => [0, Math.sin(frame() / 25) * 12, 0]}>
          <Text3D size={1.4} depth={0.4} material={materials.gold}>
            NSH
          </Text3D>
        </Group3D>
      </Scene3D>
      <View style={{ position: "absolute", left: anchor.x - 240, top: anchor.y, width: 480 }}>
        <Text style={{ color: "#f1f5f9", fontSize: 34, textAlign: "center" }}>Text3D</Text>
      </View>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="lettering" width={1920} height={1080} fps={30} durationInFrames={90} component={Lettering} />);
```
