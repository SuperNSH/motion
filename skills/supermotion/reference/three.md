# Three: 3D Scenes, Physics & Contact Math

`<Scene3D>` renders one PBR frame via `supermotion-3d`: on `wgpu` under `--renderer gpu` (or `auto` on frames with a 3D scene), drawing the GPU texture directly without a CPU copy, or on the CPU rasterizer under `--renderer cpu`. On one machine, frames are byte-identical at any worker count; GPU vs CPU and cross-machine float math can differ in the last bit, so compare 3D renders with `supermotion diff --threshold 0.98`.

All child props are read when the scene paints, so reactive expressions (`rotation={() => [0, frame() * 1.2, 0]}`) animate. `Scene3D`'s `width` and `height` are read once at mount.

## 1. Coordinate System, Primitive Axes & Floor Contact Math

- **Axes:** `+Y` is up, camera looks down `-Z`, world units are meters, `rotation` is `[rx, ry, rz]` in **degrees**.
- **Never guess resting heights.** Every primitive is centered on its local origin. When resting objects on a plinth whose top face sits at `plinthTop = plinthY + plinthHeight / 2`, compute exact `y` from the geometry arguments so nothing sinks or floats:

| Geometry | `args` (defaults) | Default Orientation | Exact `y` Resting on `plinthTop` |
|---|---|---|---|
| `box` | `[w, h, d]` (`1, 1, 1`) | Axis-aligned, centered | `plinthTop + h / 2` |
| `roundedBox` | `[w, h, d, r]` (`1, 1, 1, 0.15`) | Axis-aligned, centered (`r <= min/2`) | `plinthTop + h / 2` |
| `sphere` | `[r]` (`1`) | Centered | `plinthTop + r` |
| `cylinder` | `[r, h]` (`0.5, 1`) | Upright along `+Y` | `plinthTop + h / 2` |
| `cone` | `[r, h]` (`0.5, 1`) | Upright along `+Y`, base at `-h/2` | `plinthTop + h / 2` |
| `capsule` | `[r, length]` (`0.4, 1`) | Upright along `+Y`, total height `length + 2r` | `plinthTop + length / 2 + r` |
| `torus` | `[R, tube]` (`1, 0.35`) | **Lies FLAT in horizontal XZ plane!** | Flat: `plinthTop + tube` · **Upright (`rotation={[90, 0, 0]}`): `plinthTop + R + tube`** |
| `plane` | `[w, h]` (`1, 1`) | **Vertical in XY plane, normal `+Z`!** | Floor: `rotation={[-90, 0, 0]}`, `position={[0, plinthTop, 0]}` |
| `icosahedron` | `[r, detail]` (`1, 0`; detail `0..4`) | Centered | `plinthTop + r` |
| `tetrahedron` | `[r, detail]` (`1, 0`; detail `0..4`) | Centered | `plinthTop + r / Math.sqrt(3)` (detail `0`; `plinthTop + r` subdivided) |
| `octahedron` | `[r, detail]` (`1, 0`; detail `0..4`) | Centered | `plinthTop + r` |
| `dodecahedron` | `[r, detail]` (`1, 0`; detail `0..4`) | Centered | `plinthTop + r * ((1 + Math.sqrt(5)) / (2 * Math.sqrt(3)))` (detail `0`; `plinthTop + r` subdivided) |
| `torusKnot` | `[R, minor, p, q, tube]` (`1, 0.4, 2, 3, 0.12`) | Centered in XY (`p, q` in `1..512`) | `plinthTop + R + minor + tube` |
| `ring` | `[inner, outer, segments]` (`0.5, 1, 32`) | Flat in XY plane, normal `+Z` | Flat (`rotation={[-90, 0, 0]}`): `plinthTop` |
| `frustum` | `[bottomRadius, topRadius, height, segments]` (`0.5, 0.25, 1, 32`) | Upright along `+Y`, centered (`segments` `3..512`, cap omitted when radius `0`) | `plinthTop + height / 2` |
| `circle` | `[radius, segments]` (`1, 32`) | Flat in XY plane, normal `+Z` (`segments` `3..512`) | Flat (`rotation={[-90, 0, 0]}`): `plinthTop` |

**Common contact bugs to avoid:**
- A `torus` without `rotation={[90, 0, 0]}` lies flat like a coaster; placing an upright `torus` at `plinthTop + tube` sinks half the ring through the plinth.
- A `plane` without `rotation={[-90, 0, 0]}` stands vertically like a wall.
- For a floating plinth slab (`roundedBox` of height `0.4` centered at `y = 0`), `plinthTop = 0.2`.

## 2. Camera Framing, Studio Lighting & Callouts

### Elevated 3/4 Framing (Never Flat Eye-Level)
- **Elevation (`EL`):** `16°–22°` above the subject's center (`height = radius * Math.sin(el)`). Flat shots (`EL < 12°`) hide the plinth plane, flatten spatial depth, and crop tall monoliths against the top frame edge.
- **Field of view (`fov`):** `34°–36°` for product and architectural studio shots (minimal perspective distortion; avoid wide-angle `> 50°`).
- **Floating plinth island:** Size the plinth (`5.2 x 0.45 x 3.6`, dark matte stone `#151922`, roughness `0.72`) and pull the camera back enough (`radius ~ 7.5–9.5`) so the whole island silhouette floats cleanly inside dark studio space with breathing room above every monolith.
- **Ease camera sweeps:** Never run `turntable` or `orbit` at flat constant speed (reads as a screensaver). Pass an eased frame via `interpolate(..., Easing.inOut(Easing.cubic))` and turn `45°–150°` rather than spinning endlessly.

### Physical Lighting Calibration
- **Key light:** `<Light type="directional" intensity={2.2–2.8} position={[4, 7, 4]} />`. With `shadows` on, every directional, spot and point light casts a PCF shadow map and `castShadow={false}` opts one out. A directional or spot light takes one map, a point light six 90° faces; `shadowMapSize` (`64..4096`) defaults to `2048` for a directional light and `1024` for a spot light or each point-light face.
- **Ambient fill:** Subtle `<Light type="ambient" intensity={0.15–0.35} />` so dark studio troughs stay rich.
- **Rim & accent point/spot lights:** Point and spot lights use **physical inverse-square attenuation** (`intensity / distance²`). At `3–4` world units from the subject, use **`intensity` `12–20`** (e.g., cool `#38bdf8` rim left-back + warm `#f59e0b` rim right-back) so colored specular highlights read cleanly on metals and clearcoat. Intensities of `1–2` at distance `4` are practically invisible (`2 / 16 = 0.125`).
- **Studio softboxes (`rectArea`):** `<Light type="rectArea" width={4} height={0.6} position={[0, 2.4, 3]} target={[0, 0, 0]} intensity={2} />` places a single-sided rectangular emitter at `position` aimed toward `target` (default `width = 1`, `height = 1`). Front-face emission only; `width`, `height`, `position`, and `target` can be reactive functions.
- **Tone mapping:** `"aces"` (default, filmic AP1 RRT+ODT, rich contrast on dark studio scenes), `"neutral"` (Khronos PBR Neutral, preserves brand hues on light grounds, crushes darks below `#505050`), `"linear"` (exact hex match for unlit/emissive graphics). Multiply `exposure` (default `1`) to fine-tune.

### Clamped 2-Line `projectToScreen` Callouts
Always check visibility (`!Number.isNaN(pt.depth)`) and clamp label coordinates inside safe margins (`96 pt` at 1080p) so callouts never clip or orphan their leader line:

```tsx
const pt = projectToScreen([1.1, PLINTH_TOP + 1.38, 0], { camera: cam, width: 1920, height: 1080 });
const visible = !Number.isNaN(pt.depth);
const cardX = Math.max(96, Math.min(1920 - 96 - 260, pt.x + 48));
const cardY = Math.max(96, Math.min(1080 - 96 - 76, pt.y - 68));
```

Format callouts as crisp 2-line spec badges (`TITLE` uppercase mono + `MATERIAL · ROUGHNESS 0.16`) connected to `(pt.x, pt.y)` with a `1px` hairline leader and a `6 pt` anchor dot.

## 3. Exports

| Export | Signature | Purpose |
|---|---|---|
| `Scene3D` | `({ width, height, camera, background?, environment?, envIntensity?, envRotation?, backgroundRotation?, backgroundBlurriness?, shadows?, antialias?, toneMapping?, exposure?, fog?, bloom?, ssao?, dof?, post?, motionBlur?, children })` | Renders its 3D children at `width x height` points (`antialias`: `1`, `2` preview, `4` final). `environment` is a preset (`"studio"`, `"sunset"`, `"night"`, `"none"`) or `{ src }` with a Radiance `.hdr` or PNG/JPEG/WebP equirectangular map. `envIntensity` scales the environment (`0` turns it off, backdrop included); reactive `envRotation` (radians around `+Y`) turns the map for reflections and, unless `backgroundRotation` is set, for the backdrop. `background="environment"` paints the tone-mapped map behind the objects, turned by reactive `backgroundRotation` (radians around `+Y`, default `envRotation`) and softened by reactive `backgroundBlurriness` (`0..1`, default `0` is sharp) through the map's mip chain; a colour or omitting it is as before. Set `camera.orthoHeight` for orthographic/isometric projection. `motionBlur` (`{ samples?, shutterAngle? }`) evaluates centered subframes and accumulates pre-tonemap linear HDR radiance before bloom, tone mapping, and `post`. |
| `Mesh` | `({ geometry \| src, args?, colors?, instances?, position?, rotation?, scale?, material?, animation?, animationTime?, animationLoop?, castShadow?, receiveShadow? })` | Primitive geometry or glTF/GLB model from `src` (loads PBR `baseColor`, `metallicRoughness`, `normal`, `emissive`, `occlusion` textures plus `KHR_texture_transform`, `KHR_materials_sheen`, `KHR_materials_anisotropy`, `KHR_materials_iridescence`, `KHR_materials_transmission`, `ior`, `volume`, `clearcoat`, `emissive_strength`, `unlit`), with optional per-vertex `colors` and GPU-instanced `instances`. `rotation` in degrees. `animationTime` plays a glTF animation clip (Section 8). |
| `Lathe3D` | `({ points, segments?, phiStart?, phiLength?, colors?, instances?, position?, rotation?, scale?, material?, castShadow?, receiveShadow? })` | Revolves a 2D `[radius, y]` profile around `+Y` with optional per-ring or per-vertex `colors`. |
| `Ring3D` | `({ innerRadius?, outerRadius?, segments?, instances?, position?, rotation?, scale?, material?, castShadow?, receiveShadow? })` | Annulus disc in the XY plane (`+Z` normal). |
| `Polygon3D` | `({ points, instances?, position?, rotation?, scale?, material?, castShadow?, receiveShadow? })` | Ear-clipped 2D polygon mesh in the XY plane. |
| `Tube3D` | `({ path, radius, tubularSegments?, radialSegments?, closed?, instances?, position?, rotation?, scale?, material?, castShadow?, receiveShadow? })` | Parallel-transport circular tube swept along a 3D polyline `path`. |
| `Extrude3D` | `({ contours, depth, bevelSize?, bevelSegments?, instances?, position?, rotation?, scale?, material?, castShadow?, receiveShadow? })` | Extrudes 2D contour rings with optional rounded bevels (`bevelSize`, `bevelSegments`). |
| `CustomMesh3D` | `({ positions, indices?, normals?, uvs?, colors?, instances?, position?, rotation?, scale?, material?, castShadow?, receiveShadow? })` | Arbitrary indexed/non-indexed mesh with auto-computed normals if omitted and optional vertex `colors`. |
| `Group3D` | `({ position?, rotation?, scale?, children })` | Hierarchical transform pivot (place at hinges/joints). |
| `Light` | `({ type, color?, groundColor?, intensity?, position?, target?, angle?, width?, height?, castShadow?, shadowMapSize?, shadowSoftness?, shadowStrength?, shadowRadius?, shadowBounds? })` | `directional`, `point`, `spot` (`angle` in degrees), `ambient`, `hemisphere` (`color` sky + `groundColor`), or `rectArea` (`width`, `height` in world units, default `1`, oriented from `position` toward `target`). The shadow controls apply to that light; a light that casts a shadow needs a direction (directional and spot: `position` ≠ `target`; point: a finite `position`). |
| `Surface3D` | `({ fn, u?, v?, steps?, colorBy?, material?, position?, rotation?, scale?, castShadow?, receiveShadow? })` | Parametric surface `fn(u, v) => [x, y, z]`. |
| `Line3D` | `({ points, width?, color?, position?, rotation?, scale? })` | Camera-facing mitred ribbon through `>= 2` world points. |
| `GridHelper3D` | `({ size?, divisions?, colorCenter?, colorGrid?, lineWidth?, position?, rotation?, scale? })` | Horizontal XZ grid (`y = 0`) built from `Line3D` (`size` default `10`, `divisions` `10` in `1..200`, `lineWidth` `0.02`). |
| `AxesHelper3D` | `({ size?, lineWidth?, position?, rotation?, scale? })` | RGB XYZ axes helper (`+X` `#ef4444`, `+Y` `#22c55e`, `+Z` `#3b82f6`, `size` default `1`, `lineWidth` `0.03`). |
| `Edges3D` | `({ geometry \| src, args?, threshold?, color?, width?, opacity?, position?, rotation?, scale? })` | Crisp CAD/blueprint crease and boundary edge overlay extracted from a primitive geometry or glTF `src` model (dihedral angle `>= threshold`, default `15°`, `0..180`; `width` default `0.02`, `color` default `"#ffffff"`, `opacity` default `1`). |
| `Points3D` | `({ positions, colors?, sizes?, size?, color?, opacity?, sizeAttenuation?, blending?, map?, position?, rotation?, scale? })` | Camera-facing billboard particle cloud with soft circular discs or textured sprites (`size` default `0.1` in world units when `sizeAttenuation` is `true`, viewport pixels when `false`). |
| `Sprite3D` | `({ position?, size?, center?, rotation?, color?, opacity?, sizeAttenuation?, blending?, depthTest?, map?, scale? })` | Camera-facing unlit billboard card (`size` `number \| [w, h]`, default `[1, 1]`; `center` anchor in `0..=1`, default `[0.5, 0.5]`; `rotation` in degrees rolled in-plane around camera view axis; `depthTest` default `true`). |
| `Reflector3D` | `({ width?, depth?, color?, reflectivity?, fresnel?, roughness?, position?, rotation?, scale? })` | Planar mirror quad in local XZ (`+Y` normal; defaults `10 x 10`, white tint, `reflectivity: 0.6`, `fresnel: 0.5`, `roughness: 0`) drawing a clipped, screen-space-matched reflection overlay over opaques on CPU and GPU. |
| `Text3D` | `({ children, size?, depth?, bevelSize?, bevelSegments?, lineHeight?, align?, font?, fontFamily?, fontWeight?, fontPath?, fontSrc?, fontData?, position?, rotation?, scale?, material?, castShadow?, receiveShadow? })` | Extruded 3D text with optional bevels, multiline strings (`\n`, `lineHeight` default `1.25`, `align`: `"left" \| "center" \| "right"`), registered families, local/asset TTF/OTF (`fontPath`/`fontSrc`), or base64/`data:` URIs (`fontData`). |
| `projectToScreen` | `(point, { camera, width, height }) => { x, y, depth }` | Projects a world point to 2D frame pixels; `depth` is `NaN` behind the camera. |
| `pixelSize` | `(camera, worldPoint, worldDiameter, viewportHeight) => number` | Returns the projected height in viewport pixels of a `worldDiameter` span at `worldPoint` (`0` behind camera). |
| `composeMatrix` | `({ position?, rotation?, scale? }) => number[]` | Builds a column-major 4x4 transform matrix for `instances.matrices`. |
| `sceneDesc` | `(desc: Scene3DDesc) => Scene3DDesc` | Normalizes a nested 3D scene description (CSS colors, transforms, lights, materials) for `sceneTexture` or SVG `embeds`. |
| `svgTexture` | `(svg, width, height, { embeds?, repeat?, offset?, rotation? }?) => TextureSource3D` | Builds a rasterized SVG texture spec with optional `<image href="embed:<id>" />` embeds (disk images or nested 3D scenes) and UV transforms (`repeat`, `offset`, `rotation`). |
| `sceneTexture` | `(scene, width, height, { repeat?, offset?, rotation? }?) => TextureSource3D` | Builds a nested 3D scene texture spec (rendered on GPU when GPU renderer is active, CPU otherwise; max depth 6) with optional UV transforms (`repeat`, `offset`, `rotation`). |
| `orbit` | `(frame, { radius, height, speed, start?, target? }) => Camera3D` | Orbits `target` at `speed` radians/frame from `start` (default `0`). |
| `turntable` | `(frame, durationInFrames, { radius?, height? }) => Camera3D` | One full `2π` turn over `durationInFrames`. |
| `catmullRom3` | `(points, { segments?, closed?, tension? }?) => Vec3[]` | Deterministic centripetal Catmull-Rom spline sampler (`tension` default `0.5` in `0..1`, `0` uniform, `1` chordal; `segments` default `16`, capped at 65,536 points). |
| `cubicBezier3` | `(p0, p1, p2, p3, segments?) => Vec3[]` | Deterministic cubic Bézier sampler (`segments` default `24` in `1..1024`). |
| `ringInstances` | `(count, radius, { y?, faceCenter?, scale?, colors? }?) => Instances3D` | Builds `Instances3D` arranged on an XZ circle (`faceCenter` aims `-Z` toward `[0, y, 0]`). |
| `gridInstances` | `(rows, cols, spacing?, { y?, scale?, colors? }?) => Instances3D` | Builds a centered XZ `Instances3D` grid (`spacing` default `1` or `[sx, sz]`). |
| `lookAtAngles` | `(from, to) => Vec3` | Returns `[rx, ry, 0]` degrees orienting local `-Z` at `from` toward `to`. |
| `fitCamera` | `({ min, max }, { fov?, aspect?, direction?, padding? }?) => Camera3D` | Frames an axis-aligned `{ min, max }` box along `direction` (default `[0.6, 0.4, 1]`) with `padding` (default `1.2`, `fov` `45`, `aspect` `16/9`). |
| `materials` | `Record<"chrome" \| "gold" \| "plastic" \| "matte" \| "glass", Material3D>` | Built-in PBR presets. |
| `shaderMaterial` | `(wgsl, options?) => Material3D` | Builds a custom WGSL fragment material (`fn shade_custom(input: CustomInput) -> vec4f`) with `time`, up to 16 `uniforms`, `transparent`, `blending`, `doubleSided`, `map`, `clipPlane`, `wireframe`, and `flatShading` (GPU renderer only). |

Types: `Vec2`, `Vec3`, `ColorInput3D`, `Blending3D`, `Camera3D` (`position`, `target`, `up?`, `fov?`, `near?`, `far?`), `Material3D` (`color`, `metalness`, `roughness`, `clearcoat`, `clearcoatRoughness`, `sheen`, `sheenColor`, `sheenRoughness`, `toonSteps`, `anisotropy`, `anisotropyRotation`, `iridescence`, `iridescenceIor`, `iridescenceThickness`, `transmission`, `ior`, `thickness`, `attenuationColor`, `attenuationDistance`, `emissive`, `emissiveIntensity`, `opacity`, `wireframe`, `flatShading`, `doubleSided`, `unlit`, `blending`, `map`, `emissiveMap`, `normalMap`, `roughnessMap`, `metalRoughMap`, `aoMap`, `shadowCatcher`, `clipPlane`, `shader`), `ShaderMaterial3D`, `ShaderMaterialOptions3D`, `ShaderUniformValue3D`, `TextureSource3D`, `SvgEmbed3D`, `Instances3D`, `GridHelper3DProps`, `AxesHelper3DProps`, `Points3DProps`, `Sprite3DProps`, `Reflector3DProps`, `Edges3DProps`, `Scene3DDesc`, `LightDesc3D`, `ObjectDesc3D`, `Geometry`, `Environment3D` (`"studio" | "sunset" | "night" | "none" | { src: string }`), `ToneMapping3D` (`"aces" | "neutral" | "linear"`), `Fog3D`, `Bloom3D`, `Ssao3D`, `Dof3D`, `MotionBlur3D`, `PostFx3D`, `ShadowFlags3D`, `ScreenPoint`.
## 4. PBR Look, Materials, Nested Textures, Fog, Bloom, Depth of Field, Post-Processing & glTF

- **Environment IBL:** `"studio"` provides a dark studio with angled rectangular softboxes, roughness-convolved IBL, and multi-scattering GGX so metals hold deep troughs and razor highlights. Also `"sunset"`, `"night"`, `"none"`. Scale IBL with `envIntensity` (default `1`, `0` turns off IBL).
- **Rectangular area lights (`type="rectArea"`):** Analytic front-face-only studio softboxes with clipped polygon diffuse irradiance and Karis representative-point GGX specular (including clearcoat), matching across CPU and GPU with zero noise or LUTs. Supports reactive `position`, `target`, `width`, and `height` (`> 0`, `position != target`).
- **Custom HDRI (`.hdr`) and equirectangular maps:** `environment={{ src: "assets/studio.hdr" }}` (or `assets/sky.png`, `.jpg`, `.webp`; an asset path relative to the app directory, an `asset:/` URL from `import studio from "./studio.hdr?url"`, or a `data:` URI) lights the scene from that map on the CPU and the GPU: diffuse light comes from a 9-coefficient spherical-harmonic projection, reflections from a solid-angle-weighted mip chain sampled trilinearly at `roughness x (mip count - 1)`, so rough metals are smooth and a polished one mirrors the map's sun. The map wraps seamlessly in longitude and clamps at the poles; row 0 is the zenith. Maps are at most 8192x4096 (33,554,432 texels) with 8192 on a side, values above 65504 clamp (the GPU stores half floats), and `.hdr` files must be `FORMAT=32-bit_rle_rgbe` with `-Y +X` resolution lines (flat and RLE scanlines). `envRotation` turns reflections and, by default, the backdrop; `backgroundRotation` turns the backdrop alone.
- **Sky backdrop:** `background="environment"` paints the map behind the objects through the same camera ray, tone mapping and exposure as the scene. It follows `envIntensity` and `envRotation` until `backgroundRotation` (radians around `+Y`) turns it on its own. `backgroundBlurriness` (`0..1`, default `0`) samples the map's mip chain trilinearly at `blurriness x (mip count - 1)`, the same level on the CPU and the GPU, so `1` is the map's flat mean. Both take getters and animate every frame; a non-finite rotation or a blurriness outside `0..1` fails the render naming `Scene3D`. Without a map it is an error (`background "environment" needs environment: { src }`); `background={null}` or a colour behaves as before. Under an orthographic camera every pixel sees the forward direction, at the same level and rotation.
- **Clearcoat, Anisotropy, Sheen, Iridescence, Toon, Unlit & Additive:** `material.clearcoat` (`0..1`) and `clearcoatRoughness` add a glossy coat. `anisotropy` (`0..1`, default `0`) stretches direct-light GGX specular highlights (`directional`, `point`, `spot`, `rectArea`; clearcoat stays isotropic) into brushed-metal streaks using a world-derived tangent frame (`+Y` up, `+X` fallback when `|n.y| > 0.99`), rotated in the tangent plane by `anisotropyRotation` (radians, default `0`, matching `envRotation` and texture `rotation`). `sheen` (`0..1`), `sheenColor` (default `"#ffffff"`), and `sheenRoughness` (`0..1`, default `0.5`, clamped internally to `>= 0.04`) add a cloth/velvet Charlie microfacet grazing lobe and ambient/IBL rim. `iridescence` (`0..1`, default `0`), `iridescenceIor` (`1..2.5`, default `1.3`), and `iridescenceThickness` (`0..1200` nm, default `380`) add thin-film Airy interference (Belcour & Barla / `KHR_materials_iridescence`) shifting specular Fresnel tint across viewing angle and film thickness for soap bubbles, AR coatings, and anodized shells (`0` leaves base PBR bit-identical). `toonSteps` (`0` for PBR, or `2..16`) quantizes each direct light's `N·L` diffuse term via `ceil(saturate(N·L) * steps) / steps` (keeping `N·L <= 0` at `0`) with a crisp `smoothstep` cel specular highlight when glossy (`roughness < 0.8`), composing cleanly with `clearcoat`, `shadows`, `clipPlane`, and `emissive`. `unlit: true` bypasses PBR lighting for crisp UI/display screens; `blending: "additive"` adds RGB glow without writing depth.
- **Custom WGSL shader materials (`shaderMaterial` / `material.shader`):** Provide WGSL helper functions and `fn shade_custom(input: CustomInput) -> vec4f` (max 32 KiB; `@group`, `@binding`, `@vertex`, `@fragment`, `@compute`, `@workgroup_size`, `enable`, `diagnostic`, and `requires` are rejected). `CustomInput` supplies `world: vec3f`, `normal: vec3f`, `uv: vec2f`, `color: vec4f`, `view_dir: vec3f`, `time: f32`, `eye: vec3f`, and `front_facing: bool`; `sample_map(uv)` samples `material.map` (white when unbound) via `textureSampleLevel` and `normalize_or(v, fallback)` normalizes safely. Pass up to 16 `uniforms` as either a named object (sorted deterministically, exposed as typed `params.u.<name>` for `f32`, `vec2f`, `vec3f`, `vec4f`, or linear-converted CSS color strings) or an array (`params.u[i]: vec4f`). Use `material={() => shaderMaterial(WGSL, { time: frame() / fps, uniforms: { ... } })}` to animate every frame without recompiling the cached pipeline (LRU cap 64). Custom shaders integrate with depth testing, `clipPlane`, `fog`, HDR `bloom`, tone mapping, `transparent`, `discard`, `blending: "additive"`, `doubleSided`, `wireframe`, `InstancedMesh`, and `Reflector3D`. Validation runs under `wgpu` error scopes without panicking or poisoning the device. Custom WGSL shaders require `--renderer gpu` (`--renderer auto` picks GPU when available); `--renderer cpu` fails naming `shader` and `--renderer gpu`.
- **Particle clouds (`Points3D`):** `<Points3D positions={...} />` renders unlit camera-facing billboard quads sorted back-to-front by camera depth with deterministic point-index tie-breaking, depth-tested against opaque geometry (`depthWrite: false`). Without `map`, points shade as soft circular discs (`smoothstep` radial falloff); `map` multiplies by sampled texture RGBA across UV `0..1`. Reactive `positions`, `colors`, `sizes`, `size`, `color`, and `opacity` animate per frame; `sizeAttenuation` (default `true`) switches between world-unit perspective sizing and viewport pixel sizing (`false`), and `blending` supports `"normal"` and `"additive"`. Also accepted in `ObjectDesc3D` (`kind: "points"`).
- **Billboard sprites (`Sprite3D`):** `<Sprite3D map={...} />` renders a camera-facing unlit RGBA quad (`color * map`, `depthWrite: false`) for floating icons, lens flares, SVG cards (`svgTexture`), and callouts across perspective and orthographic cameras. `size` (`number | [w, h]`, default `[1, 1]`) sets world units when `sizeAttenuation` is `true` or viewport logical pixels when `false`; `center` (`[x, y]`, default `[0.5, 0.5]`, `0..=1` corners) shifts the anchor point; `rotation` rolls in-plane around the camera view axis (**degrees** in TSX, converted to radians for the engine); `depthTest` (default `true`) tests against opaque geometry or draws on top when `false`; `blending` supports `"normal"` and `"additive"`. Reactive `position`, `size`, `rotation`, `color`, `opacity`, and `scale` animate per frame. Also accepted in `ObjectDesc3D` (`kind: "sprite"`).
- **Planar mirror reflections (`Reflector3D`):** `<Reflector3D width={10} depth={10} reflectivity={0.6} fresnel={0.5} roughness={0} />` renders a planar mirror in the local XZ plane (`+Y` normal, transformed by `position`, `rotation`, `scale`) using a reflected virtual camera (`view_projection * R`, keeping world geometry, lights, shadows, and environment in place while flipping culling/winding) clipped to the front side of the plane (`n · world - n · origin >= 0`, composing with per-material `clipPlane`). Strength scales as `clamp(reflectivity * (1 + fresnel * (1 - N·V)^5), 0, 1)`; `reflectivity: 0` skips the pass bit-identically. The reflected linear HDR snapshot builds a box-filtered mip chain only when `roughness > 0`, sampling trilinearly at `roughness × (mip count − 1)` for glossy floor blur. The reflector quad draws after opaques and before transparents/refraction, depth-tested and writing depth, blending `sample.rgb * color * strength` with premultiplied alpha `sample.a * strength` over whatever lies beneath (transparent void stays transparent). All props accept reactive functions in TSX; also accepted in `ObjectDesc3D` (`kind: "reflector"`).
- **Crease & boundary edges (`Edges3D`):** `<Edges3D geometry="box" />` or `<Edges3D src="model.glb" />` extracts boundary edges (1 adjacent face) and crease edges whose dihedral angle is `>= threshold` (degrees in `0..180`, default `15`, excluding coplanar triangulation splits) and draws them as unlit camera-facing line ribbons (`width` default `0.02`, `color` default `"#ffffff"`, `opacity` default `1`, capped at 16,384 segments). `threshold`, `color`, `width`, `opacity`, `position`, `rotation`, and `scale` can be reactive functions. Also accepted in `ObjectDesc3D` (`kind: "edges"`).
- **PBR multi-maps & UV transforms:** `map`, `emissiveMap`, `normalMap`, `roughnessMap` (green channel), `metalRoughMap` (glTF G=roughness, B=metalness), and `aoMap` (red channel) all accept a path/`data:` URI, `{ src, repeat?, offset?, rotation? }`, `svgTexture(...)`, or `sceneTexture(...)`. UV transforms apply in `scale -> rotate -> translate` order around `(0, 0)` with `rotation` in radians (`rot(uv * repeat) + offset`); omitting `offset` and `rotation` leaves `uv * repeat` unchanged.
- **Nested SVG & 3D scene textures:** `svgTexture(svg, w, h, { embeds, repeat, offset, rotation })` rasterizes SVG via Skia using all bundled and registered fonts; `<image href="embed:<id>" />` (or `<image href="<id>" />` matching `embeds` keys, plus relative asset paths) resolves embedded disk images or rendered child 3D scenes (`{ scene, width, height }`). `sceneTexture(scene, w, h, { repeat, offset, rotation })` renders a child 3D scene directly onto any material map (max nesting depth 6).
- **Glass (transmission):** `material={{ transmission: 1, ior: 1.5, thickness: 0.4, roughness: 0, attenuationColor: "#30ff90", attenuationDistance: 0.8 }}` is real screen-space refraction on the CPU rasterizer and the GPU renderer: the opaques and the backdrop (a colour, `background="environment"` or nothing for `background={null}`) are rendered first into a linear HDR snapshot with a box-filtered mip chain; each transmissive fragment bends the view ray by Snell's law (`refract(-V, N, 1 / ior)`), marches it `thickness` world units to the exit point, projects that to screen UV (clamped to the frame) and samples the snapshot trilinearly at `roughness × (mip count − 1)`, so `roughness: 0.5` frosts it. `attenuationColor` (an sRGB colour, default white) is reached after `attenuationDistance` (default `Infinity`, or `"infinity"` from TSX) and tints the transmitted light by Beer-Lambert (`c^(thickness / attenuationDistance)`), multiplied by the base colour. The result is energy-conserving: `(1 − transmission) × diffuse + transmission × refracted × baseColor`, plus Fresnel GGX specular from lights and the environment, clearcoat, emissive and fog. `transmission` is `0..1` (default `0`), `ior` is `1..2.5` (default `1.5`), `thickness` is `0` or more (default `0`: no displacement and no tint, the glass just shows what is behind it), `attenuationDistance` is above `0`. A material with `transmission > 0` draws after the opaques, never writes depth and does not cast shadows; `opacity` still scales its coverage. Over `background={null}` the glass keeps its specular reflections and rim (their brightness becomes alpha), and over a coloured backdrop its alpha stays 1 at `transmission: 1`. A scene without transmissive materials renders bit-identically to before on both renderers.
- **Shadow catcher & tuning:** `material={{ shadowCatcher: 0.4 }}` (`0..1` opacity) on a floor plane (`rotation={[-90, 0, 0]}`) draws only the shadow in black and stays transparent where lit; with several lights it shows every casting light's shadow. Tune each light's shadow map with `shadowMapSize` (`64..4096`, default `2048` for a directional light, `1024` for a spot light or a point-light face), `shadowSoftness` (default `1`), `shadowStrength` (`0..1`), `shadowRadius` (default `0`, uniform PCF; `> 0` enables variable-penumbra PCSS across directional, spot, and point lights), and `shadowBounds` (world radius).
- **Clipping plane (`clipPlane`):** `material={{ clipPlane: [nx, ny, nz, d], doubleSided: true }}` discards fragments where `dot(normal, worldPos) + d < 0` in both the main pass and the shadow map pass (so clipped parts leave no ghost shadows). Normal `[nx, ny, nz]` must be finite with length at least `1e-6` and is normalized automatically; pass `material={() => ({ ..., clipPlane: [0, -1, 0, cutY()] })}` to animate cross-section cutaways and reveals.
- **Bloom:** `bloom={{ threshold: 1, intensity: 0.6, radius: 0.02 }}` extracts bright pixels above `threshold` (after exposure) with a hue-preserving soft knee and 33-tap Gaussian (`radius` as fraction of viewport height; keep `0.015–0.04`). Glow spills cleanly onto transparent pixels. Push emissive meshes past threshold with `emissiveIntensity`.
- **Motion blur (`motionBlur`):** `motionBlur={{ samples: 4, shutterAngle: 180 }}` (defaults: `samples: 4`, integer `1..16`; `shutterAngle: 180`, finite `0..360`; accepts a reactive function on `<Scene3D>`). Evaluates cameras, reactive transforms, lights, particles, and glTF `animationTime` at centered subframe times `frame + ((i + 0.5) / samples - 0.5) * (shutterAngle / 360)` and averages pre-tonemap linear HDR radiance (including `background="environment"` sky rays, SSAO, and DoF) before bloom, tone mapping, and `post`, keeping bright highlights luminous instead of greying them like sRGB frame averaging. Static subframes deduplicate to a single render, and omitting `motionBlur`, passing `null`, `samples: 1`, or `shutterAngle: 0` takes the single-scene path bit-identically. Prefer this over `<Composition motionBlur>` when you want crisp 2D overlays and HDR 3D trails; note `computed()` signals cached outside `<Scene3D>` do not re-evaluate per subframe, so pass plain closures (`() => ...`).
- **Post-Processing (`post`):** `post={{ vignette: 0.4, chromaticAberration: 0.015, saturation: 1.15, contrast: 1.1, lut: "assets/grade.cube", lutIntensity: 0.8, grain: 0.05, grainSeed: frame() }}` (accepts a reactive function `post={() => ...}` on `<Scene3D>`). Applied in display output space after tone mapping across CPU and GPU (`vignette` `0..1`, `chromaticAberration` `0..0.05`, `saturation` `0..3`, `contrast` `0..3`, `lut` asset path / `asset:/` URL / `data:` URI pointing to an Adobe/IRIDAS 3D `.cube` file with `LUT_3D_SIZE` in `2..=65` and optional `DOMAIN_MIN`/`DOMAIN_MAX`, `lutIntensity` `0..1` default `1`, `grain` `0..0.5`, `grainSeed` whole number `0..4294967295`; alpha preserved untouched; omitting `post`, passing `null`, or keeping all fields at defaults / `lutIntensity: 0` skips the pass bit-identically).
- **Fog:** `{ type: "linear", near, far, color? }`, `{ type: "exp2", density, color? }`, or `{ type: "height", density, baseY?, falloff?, color? }` (defaults: `baseY: 0`, `falloff: 1`, `color: "#ffffff"`; `density >= 0`, `falloff > 0`, `density: 0` skips fog bit-identically), applied in linear HDR space before exposure/tone mapping on both CPU and GPU using closed-form exponential ray integration above `baseY`.
- **glTF & textures:** `material.map` accepts PNG, JPEG, and WebP (asset/file paths or `data:` URIs). glTF/GLB models keep base-color, emissive, normal, metallic-roughness, and occlusion textures (embedded bufferViews, `data:` URIs, external URIs), sampler wrap/filter modes, `KHR_texture_transform` (`offset`, `scale`, `rotation` in radians around `(0, 0)`, preserving sampler wrap modes and distinct per-material transforms on shared images), `alphaMode` (`Auto`/`Opaque`/`Mask`/`Blend`), metalness, roughness, emissive factors, node transforms and multi-primitive meshes. `KHR_materials_sheen` (`sheenColorFactor`, `sheenRoughnessFactor`), `KHR_materials_anisotropy` (`anisotropyStrength`, `anisotropyRotation`), `KHR_materials_iridescence` (`iridescenceFactor`, `iridescenceIor`, `iridescenceThicknessMaximum`), `KHR_materials_transmission`, `KHR_materials_ior`, `KHR_materials_volume` and `KHR_materials_clearcoat` map directly to the corresponding `Material` fields (Section 7); out-of-range, non-finite, or malformed extension fields fail the load naming the material; the glTF `alphaMode` and base colour are kept. Passing `material` on `<Mesh src={...} />` overrides all glTF materials. `animation` and `animationTime` play the file's animation clips, skinned ones included (Section 8).

## 5. Complete Studio Example

Elevated 3/4 studio plinth (`EL 19°`, `FOV 35°`), exact surface-contact math, inverse-square rim lights, and clamped 2-line `projectToScreen` callout:

```tsx
import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, Easing, Light, Mesh, Scene3D, interpolate, materials, projectToScreen, useCurrentFrame } from "supermotion";

const PLINTH_H = 0.44;
const PLINTH_TOP = PLINTH_H / 2;
const TORUS_R = 0.52;
const TORUS_TUBE = 0.14;

function Studio() {
  const frame = useCurrentFrame();
  const az = () => interpolate(frame(), [0, 150], [-0.45, 0.35], { easing: Easing.inOut(Easing.cubic), extrapolateRight: "clamp" });
  const radius = 8.4;
  const el = (19 * Math.PI) / 180;
  const cam = () => ({
    position: [Math.sin(az()) * radius * Math.cos(el), Math.sin(el) * radius + 0.3, Math.cos(az()) * radius * Math.cos(el)] as [number, number, number],
    target: [0, 0.65, 0] as [number, number, number],
    fov: 35,
  });
  const anchor = () => projectToScreen([1.15, PLINTH_TOP + TORUS_R * 2 + TORUS_TUBE, 0], { camera: cam(), width: 1920, height: 1080 });

  return (
    <AbsoluteFill style={{ backgroundColor: "#0a0d14" }}>
      <Scene3D width={1920} height={1080} camera={cam} environment="studio" shadows antialias={4} toneMapping="aces" bloom={{ threshold: 1.1, intensity: 0.45, radius: 0.025 }}>
        <Light type="directional" intensity={2.5} position={[4, 7.5, 4.5]} />
        <Light type="ambient" intensity={0.22} />
        <Light type="point" color="#38bdf8" intensity={18} position={[-3.4, 2.6, -2.6]} />
        <Light type="point" color="#f59e0b" intensity={14} position={[3.6, 2.0, -2.2]} />
        <Mesh geometry="roundedBox" args={[5.4, PLINTH_H, 3.6, 0.05]} position={[0, 0, 0]} castShadow={false} material={{ color: "#151922", roughness: 0.72, metalness: 0.1 }} />
        <Mesh geometry="sphere" args={[0.56]} position={[-1.25, PLINTH_TOP + 0.56, 0.1]} material={{ color: "#e8ecf2", roughness: 0.24, clearcoat: 1, clearcoatRoughness: 0.06 }} />
        <Mesh geometry="cylinder" args={[0.42, 1.35]} position={[0, PLINTH_TOP + 1.35 / 2, -0.35]} material={materials.chrome} />
        <Mesh geometry="torus" args={[TORUS_R, TORUS_TUBE]} rotation={[90, 0, 0]} position={[1.15, PLINTH_TOP + TORUS_R + TORUS_TUBE, 0]} material={materials.gold} />
      </Scene3D>
      <View style={{ position: "absolute", left: Math.max(96, Math.min(1560, anchor().x + 36)), top: Math.max(96, Math.min(900, anchor().y - 52)), padding: 14, borderRadius: 10, backgroundColor: "rgba(12,16,26,0.82)", borderWidth: 1, borderColor: "rgba(255,255,255,0.16)" }}>
        <Text style={{ color: "#f8fafc", fontSize: 20, fontWeight: 700 }}>BRUSHED GOLD TORUS</Text>
        <Text style={{ color: "#94a3b8", fontSize: 16 }}>METALLIC 1.0 · R 0.18</Text>
      </View>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="studio" width={1920} height={1080} fps={30} durationInFrames={150} component={Studio} />);
```

## 6. Limits

- With `shadows` on, every directional, spot and point light casts a shadow unless it sets `castShadow={false}`: one orthographic map per directional light (default `2048x2048`), one perspective map per spot light fitted to its cone (default `1024x1024`), six 90° perspective faces per point light (`1024x1024` each); `shadowMapSize` `64..4096` overrides per light. A scene takes at most 24 shadow layers (a point light counts six); more fail the render naming the light. A light that casts a shadow with a zero direction or a non-finite position fails the render naming it too. Wireframe and transparent meshes do not cast shadows. A scene with a single directional light renders bit-identically to the earlier single-map renderer on the CPU and the GPU.
- Scene description cap: 8 MiB per scene (~3 `Surface3D` grids of 256 steps); store retains the 128 most recent scenes up to 64 MiB.
- Camera view parallel to `up` automatically falls back to `Z` (or `X`), so straight-down top views render cleanly.
- Native Studio live preview (`supermotion preview`) renders `<Scene3D>` (including `<Text3D>`) through a persistent `supermotion preview-3d` helper subprocess, capped at 960 px on the longest side (aspect ratio preserved, never upscaled) on the GPU with automatic CPU fallback (helpers exported for preview tests: `previewPathsFrom`, `createPreview3dClient`, `Preview3dPaths`, `Preview3dTransport`, `Preview3dClient`). Embedded `<Player>` outside `supermotion preview` still draws an empty box.
- GPU vs CPU bloom matches to ~48 dB (float texture vs f32), not byte-for-byte; a scene lit by an environment map with a sky backdrop matched to 65-68 dB on the test maps, and a turned or blurred backdrop 56-70 dB (hard-edged test bands at the half-blur are the low end). Errors fail the render naming the component (`Mesh: unknown geometry "blob"`).
- glTF animation plays node TRS clips, morph target `weights` channels and skins; a model without clips fails the render when `animationTime` is given. A primitive takes at most 64 morph targets and 64 MiB of position and normal deltas; a `mesh.weights` or `node.weights` array whose length differs from the mesh's morph target count, and a `weights` channel whose output is not one weight per target per keyframe (three for `CUBICSPLINE`), fail the render naming the clip, node or mesh.
- Transmission is one screen-space layer: a transmissive mesh refracts the opaque geometry and the backdrop rendered before it, not other glass (glass behind glass sees the opaque scene; the nearer glass blends over), not the caustics it would cast, and not standard transparent objects behind it; the refracted sample clamps at the frame edge. Use the Cycles pass (Section 7) for those. GPU glass matches the CPU to 44-60 dB PSNR depending on antialiasing, like the rest of the 3D pipeline.
- `<Reflector3D>` renders one mirror pass per visible reflector (`reflectivity > 0`, camera on the `+Y` front side), excluding other reflectors, transmissive glass (`transmission > 0`), and shadow catchers to prevent recursion. Reflected pixels reuse the main viewport projection and clamp at screen edges; objects already using `material.clipPlane` are clipped by both planes.

## 7. External Assets: Sculta CAD and Baku Blender

### Sculta → `supermotion`
Sculta (`npx -y sculta-3d`, a WASM CLI, zero install) turns a parametric script into a watertight mesh, a `.glb` and a dimensioned 3-view `.svg` blueprint in one call:

```sh
npx -y sculta-3d eval --strict --scene --out assets/rotor.glb --draw assets/rotor-blueprint.svg rotor.sculta
```

- `--scene` exports every named part as its own node, so each keeps the material from `mat(name, color=(r,g,b), metallic=, roughness=)`. Prefix throwaway cutters with `_` (or `del()` them) or they ship too; without `--scene` only the last part is written.
- Sculta is Z-up in the script's unit (`units("mm")`); the `.glb` is already Y-up in metres, so a 140 mm flange arrives as 0.14 units. Scale it in the scene (`<Mesh src="assets/rotor.glb" scale={7} />`), not in the script.
- `--draw` writes a light 1200×900 sheet with FRONT/RIGHT/TOP/ISO views, dimension lines and a title block (`SIZE`, `VOL`, `GENUS`, `WATERTIGHT`). Import it as an image asset (`import bp from "./assets/rotor-blueprint.svg"`, keys `url` and `size`, 1200×900 pt) and place it with `<Img src={bp} />` on a light card over the dark studio; `<Svg src>` takes SVG markup, not a path.

```tsx
<View style={{ position: "absolute", left: 96, top: 150, width: 1040, height: 780, borderRadius: 6, overflow: "hidden" }}>
  <Img src={bp} style={{ width: "100%", height: "100%" }} />
</View>
<Scene3D width={1920} height={1080} camera={cam} environment="studio" shadows antialias={4}>
  <Light type="directional" intensity={2.5} position={[4, 7, 4]} />
  <Light type="point" color="#38bdf8" intensity={18} position={[-3.4, 2.6, -2.6]} />
  <Mesh geometry="plane" args={[12, 12]} rotation={[-90, 0, 0]} material={{ shadowCatcher: 0.4 }} />
  <Mesh src="assets/rotor.glb" scale={7} rotation={() => [0, frame() * 1.2, 0]} />
</Scene3D>
```

### Baku → `supermotion`
Baku (`curl -fsSL https://anoma.ly/release/baku/cli/stable/install | sh`, then `ba`) drives a headless Blender 5.3 daemon with Psychoscript (bpy-identical JavaScript, no Python). One named session per asset, shut down when done:

```sh
ba --session knot session.reset --width 1920 --height 1080 --samples 160
ba --session knot script.run --path knot-scene.js            # D.objects, D.materials, bpy.ops.mesh.primitive_*, bulk.mesh_upload
ba --session knot camera.fit --camera Cam --objects '["Knot","Plinth"]' --fill 0.78 --apply true
ba --session knot export.glb --path assets/knot.glb --objects '["Knot","Plinth"]'
ba --session knot render.frame --preset scene --camera Cam --engine CYCLES --device GPU --samples 160 --film_transparent true --width 1920 --height 1080 --path assets/knot-cycles-rgba.png
ba --session knot session.shutdown
```

- `export.glb` writes a native Y-up GLB: node translations kept (not baked), `doubleSided`, plus `KHR_materials_transmission`, `KHR_materials_ior` and `KHR_materials_clearcoat` when the Principled BSDF uses Transmission Weight or Coat Weight. Inside `script.run` the write needs `--root`; the CLI writes anywhere.
- `render.frame --film_transparent true` writes a straight-alpha RGBA PNG; `--engine CYCLES --device GPU` gives real refraction (EEVEE glass needs `material.use_raytrace_refraction` and `scene.eevee.use_raytracing`). An `is_shadow_catcher` floor grounds the object inside the alpha. Check framing with `--preset workbench` first; it costs ~50 ms.
- Load the `.glb` with `<Mesh src="assets/knot.glb" />` for a live, rotating asset and composite the Cycles pass with `<Img src={cycles} />` (`import cycles from "./assets/knot-cycles-rgba.png"`; a plain path string draws nothing); cross-dissolving between them shows the same asset in both engines.
- Always end with `ba --session <name> session.shutdown`, or the Blender daemon stays resident. `session.ping` on a shut-down name starts a fresh daemon, so verify with `ps`, not `ping`.

### glTF glass in `supermotion-3d`
`<Scene3D>` refracts `KHR_materials_transmission` glass in real time (Section 4): `transmissionFactor` becomes `transmission`, `KHR_materials_ior` becomes `ior`, `KHR_materials_volume` becomes `thickness`, `attenuationColor` and `attenuationDistance`, and `KHR_materials_clearcoat` becomes `clearcoat` and `clearcoatRoughness`; the material's `alphaMode` and base colour stay as exported. Clear glass (`transmissionFactor: 1`) is visible, bends what is behind it by `ior` over `thickness` units and takes the volume's tint, on the CPU and the GPU, byte-identical at 1 and 4 workers. A glTF with an out-of-range value (for example `ior` below `1`) fails the load naming the material. Baku's `export.glb` writes these extensions from the Principled BSDF's Transmission Weight, IOR and Volume, so a Blender glass arrives as `supermotion-3d` glass. The Cycles RGBA pass is still the choice for multi-bounce raytraced refraction, glass behind glass and caustics; `supermotion-3d` refracts one layer per pixel and does not cast light through glass.

## 8. glTF Animation Playback

`<Mesh src="hero.glb" animation="Walk" animationTime={() => frame() / fps} />` plays a glTF 2.0 clip: node `translation`, `rotation` and `scale` keyframes (`LINEAR` with slerp, `STEP`, `CUBICSPLINE` with Hermite tangents) through the node hierarchy, morph target `weights` keyframes (`LINEAR`, `STEP`, `CUBICSPLINE`), and skinned meshes (`skins` with `JOINTS_0`, `WEIGHTS_0` and `inverseBindMatrices`) with linear-blend skinning of positions and normals. The model is parsed once per `src` and posed per frame on the host, before the scene reaches the CPU rasterizer or the GPU renderer, so the frames are byte-identical at any worker count and the GPU matches the CPU as for any 3D scene.

- `animation`: a clip name (`"Walk"`) or its index (`0`); without it the first clip plays. A name the file lacks fails the render listing its clips (`Mesh: a model has no animation named "Run"; its animations are Idle, Walk`); an index past the end names the count.
- `animationTime`: seconds into the clip, read on every frame when it is a function, so `() => frame() / fps` plays the clip at the composition's frame rate and `() => interpolate(frame(), [30, 90], [0, 2], { extrapolate: "clamp" })` scrubs it. `animation` without `animationTime` fails the render.
- `animationLoop` (default `true`): wraps the time into `[0, duration)`, so `t = duration` shows the first pose again; `false` holds the first and last keyframes outside the clip.
- `position`, `rotation`, `scale` and `material` apply on top of the pose, and the material replaces every glTF material. Rigid node animation reuses the parsed mesh; only skinned meshes and morphed meshes with a non-zero weight are deformed per frame.
- Morph targets: a still `<Mesh src="face.glb" />` bakes the file's default weights (`node.weights` replaces `mesh.weights`; without either, every weight is 0), displacing positions and normals by `weight × delta` and renormalizing the normals. A `weights` channel drives the same weights per frame and replaces the static ones from its first key on. Displacements are applied before skinning, so a morphed skinned mesh is skinned in its morphed shape; a primitive without normals is flat-shaded, so its face normals follow the morphed triangles. `TANGENT` deltas are ignored. Primitives of one mesh must agree on their morph target count (primitives without targets are fine), and every primitive with targets follows the node's weights.
- Blender's glTF exporter (*Animation* on) and Sketchfab downloads keep their clips inside the `.glb`; a file with several clips needs `animation` to pick one, otherwise the first plays. Convert an FBX with Blender first.

```tsx
const frame = useCurrentFrame();
const { fps } = useVideoConfig();
<Scene3D width={1920} height={1080} camera={cam} environment="studio" shadows antialias={4}>
  <Light type="directional" intensity={2.5} position={[4, 7, 4]} />
  <Mesh src="assets/hero.glb" animation="Walk" animationTime={() => frame() / fps} />
</Scene3D>
```
