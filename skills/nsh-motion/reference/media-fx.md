# Media, Effects, Vector Shapes, WebGPU & Lottie

Video clips, animated images, CSS/WGSL effect chains, frosted glass, circular zoom loupes, layer mattes, SVG/path geometry, headless `nsh-webgpu` `<Canvas>`, and Lottie playback. Every output is deterministic and pure in the composition frame.

## 1. Video, Images & Animated Images

Import local files (`import clip from "./assets/clip.mp4"`; `import photo from "./assets/photo.png"`). Remote `http(s)` URLs require `--allow-network`. Plain relative path strings on `<Img>` draw nothing; `.apng` is not an importable asset and takes a path string (`src="./anim.apng"`).

| Export | Signature | Notes |
|---|---|---|
| `Video` | `<Video src trimStart? trimEnd? playbackRate? muted? loop? reverse? freezeAt? resizeMode? ...SoundProps style? />` | Native frame-by-frame decode (6-frame lookahead). `trimStart`/`trimEnd` in clip seconds. `playbackRate` may be a number or `(localFrame) => number` (function requires `muted` and finite `<Sequence>`). Sound is mixed unless `muted`, `reverse`, or `freezeAt`. |
| `Img` | `<Img src style? />` | Displays an imported image (PNG, JPEG, WebP, SVG, or gzip-compressed `.svgz` up to 32 MB inflated) or `--allow-network` URL. |
| `AnimatedImage` | `<AnimatedImage src trimStart? trimEnd? playbackRate? loop? = true reverse? freezeAt? resizeMode? style? />` | Plays `.gif`, `.webp`, or `.apng` using per-frame delays (muted). |
| `useMediaInfo` | `(src: string) => () => MediaInfo \| null` | Reads `{ duration, width, height, fps, hasAudio, hasVideo }` (`null` in live preview). |

Limits: `loop`, `reverse`, and function `playbackRate` require a finite `<Sequence>`. Constant `playbackRate * sequenceRate` must stay in `0.01..100` for unmuted clips. Never mount the same `const el = <Video />` JSX node twice — wrap in a component function or use `<Effects split={...}>`.

## 2. Effects, Frosted Glass, Loupe & Layer Compositing

| Export | Signature | Notes |
|---|---|---|
| `Effects` | `<Effects chain={Effect[]} split? splitSide? = "right" style?>children</Effects>` | Runs `chain` in order (fuses neighbouring CSS filters and neighbouring WGSL colour passes). `split` (`0..1` or `() => number`) applies effects to one side of a horizontal wipe in a single pass with zero duplicate child decode (`splitSide`: `"right"` applies on `x >= split`, `"left"` on `x < split`). Keep chain step count and builder kinds fixed across frames while animating parameters. **Put `<Effects>` inside `<BrowserFrame>` around media only — never wrap window chrome.** |
| `Glass` | `<Glass blur? saturate? radius? tint? edge? style?>children</Glass>` | Frosted panel blurring what sits behind it, with a crisp `1px` top specular rim (`rgba(255,255,255,0.18)` on dark, `rgba(15,23,42,0.12)` on light). **Always place a luminous gradient, aurora, WebGPU shader, or lit 3D scene behind `<Glass>`** — never a pitch-black void. |
| `Loupe` | `<Loupe focusX focusY contentWidth contentHeight size? = 220 zoom? = 2.2 borderColor? borderWidth? = 3 crosshair? = true label? style?>children</Loupe>` | Circular magnified detail lens for product video and post-FX inspection, centering `(focusX, focusY)` at `zoom` magnification with a luminous rim, optional 4-tick crosshair, and label pill. Skips audio pre-pass so child `<Video>` audio is never duplicated. |
| `Layer` | `<Layer clip? matte? filters? outline? blend? opacity? style?>children</Layer>` | Unified compositing stack (`inner -> clip -> matte -> filters -> outer`). `clip`: `inset`, `rect`, `circle`, `ellipse`, or SVG `path` (with optional `feather` via WGSL). `matte`: CSS gradient, JSX element, or image in `"alpha" \| "luminance" \| "luma"` mode (`invert?`). `filters`: CSS string/object or `Fx` steps. `outline`: outside clip/matte/filters. `blend`: CSS `mixBlendMode`. Keep structural modes fixed after mount. |
| `Reveal` | `<Reveal kind start? durationInFrames? softness? easing? style?>children</Reveal>` | Soft wipe over `durationInFrames`. 12 kinds: `left`, `right`, `top`, `bottom`, `top-left`, `top-right`, `bottom-left`, `bottom-right`, `circle`, `ellipse`, `clock`, `split`. |
| `ClipTo` | `<ClipTo circle \| rounded \| path box? feather? style?>children</ClipTo>` | Masks by normalized `circle` (`0..1`), `rounded` radius (pt), or single-subpath SVG `path` (`M L H V C Q Z`, <= 128 points). |

### `Fx` Builders
- **CSS filters:** `Fx.blur(px = 4)`, `Fx.brightness(factor = 1.2)`, `Fx.contrast(factor = 1.2)`, `Fx.saturate(factor = 1.4)`, `Fx.hue(degrees = 90)`, `Fx.grayscale(amount = 1)`, `Fx.sepia(amount = 1)`, `Fx.invert(amount = 1)`.
- **Fused WGSL colour passes:** `Fx.tint({ color, amount })`, `Fx.duotone({ dark, light, amount })`, `Fx.temperature(amount = 0.3)`, `Fx.vignette({ strength, radius, softness })`, `Fx.chromaKey({ color, tolerance, softness })`, `Fx.posterize(levels = 6)`, `Fx.dither({ levels })`, `Fx.grain({ amount, size })`, `Fx.filmGrain({ amount = 0.08, size = 1.5 })` (midtone-weighted), `Fx.levels({ black, white, gamma, outBlack, outWhite })`, `Fx.vibrance({ amount = 0.5 })`, `Fx.scanlines({ opacity, period })`, `Fx.lightLeak({ color, intensity, speed, x, y, spread })`.
- **LUT pass:** `Fx.lut({ cube, intensity = 1 })` — standalone 1D (up to 1024) or 3D (trilinear, resampled to 15³) `.cube` table pass.
- **Resample passes:** `Fx.wave`, `Fx.ripple`, `Fx.swirl`, `Fx.fisheye(strength = 0.35)`, `Fx.pixelate(size = 16)`, `Fx.mirror(axis = "x"|"y"|"both")`, `Fx.kaleidoscope({ segments, rotation })`, `Fx.glitch({ amount, shift, split, bands })`, `Fx.chromaticAberration(amount = 4)`, `Fx.zoomBlur({ strength, x, y })`, `Fx.halftone({ size, paper, angle, shape, invert, colorMode, ink })`, `Fx.vhs({ burst, jitter, bleed })`, `Fx.crt({ curvature, scanlines, vignette })`.
- **Kernel passes:** `Fx.edge({ amount })`, `Fx.emboss({ strength, angle })`, `Fx.bloom({ intensity, threshold, radius })` (spills into transparent pixels), `Fx.anamorphicFlare({ threshold, intensity, length, color })`, `Fx.tiltShift({ focus, range, blur, angle })`, `Fx.lensBlur({ radius, threshold })`, `Fx.sharpen(amount = 0.6)`.

### Procedural Fills & Particle Layers
- **Fills (up to 4 colors, full parent by default):** `Plasma`, `Starfield`, `Aurora`, `Voronoi`, `LightRays`, `DotGrid`, `MeshGradient`, `AnimatedGradient`, `Waves`, `NoiseFill`.
- **Particles (`count` <= 5000, up to 16 colors, seeded):** `Confetti`, `Snow`, `Rain`, `Sparks`, `Bubbles`, `Fireworks`, `Embers`.

```tsx
<BrowserFrame theme="dark" url="app.example.com/grade" style={{ width: 1120, height: 680 }}>
  <Effects split={() => interpolate(frame(), [15, 95], [0.2, 0.8], { extrapolateLeft: "clamp", extrapolateRight: "clamp" })} chain={[Fx.bloom({ intensity: 0.4, threshold: 0.8 }), Fx.chromaticAberration(3), Fx.filmGrain({ amount: 0.05 })]}>
    <Video src={clip} muted style={{ width: "100%", height: "100%" }} />
  </Effects>
</BrowserFrame>
```

## 3. Vector Shapes, Paths & `<Svg>`

Path geometry (`tsx/path.ts`) represents SVG paths as `PathData` cubic contours (`PathInput`: SVG `d` string or `PathData`).

| Export | Purpose |
|---|---|
| `parsePath`, `pathLength`, `pointAtLength`, `tangentAtLength`, `pathBounds` | Parse `M L H V C S Q T A Z`, measure arc length (64 samples/curve), query points, tangents, and bounds. |
| `subpath`, `cutPath`, `evolvePath`, `getSubpaths`, `reversePath`, `transformPath`, `centerPath`, `warpPath` | Slice, draw-on (`evolvePath(progress, path)`), split contours, transform (`AffineMatrix`), center, and warp paths. |
| `catmullRom`, `morphPath`, `interpolatePaths` | Smooth spline (`tension` 0..1) and multi-contour shape morphing (`morphPath(from, to)(t)`). |
| `svgPaths`, `scanSvg` | Parse draw-on SVG subset or detect complex SVG features. |
| `Path`, `MotionPath`, `Morph` | Draw stroke/fill with `draw` (`0..1`), move/orient children along `d` (`MotionPath`), or morph between two paths (`Morph`). |
| `Svg` | `<Svg src={string \| () => string} draw? width? height? style? />`. Reactive `src` accessor supported. Simple vector SVGs draw stroke-by-stroke with `draw`; complex SVGs (gradients, `<defs>`, `<use>`, opacity, filters, etc., when `draw` is omitted) automatically render via Skia's `svg::Dom`. |
| Shape components & `make*` builders | `Rect`/`makeRect`, `Circle`/`makeCircle`, `Ellipse`/`makeEllipse`, `Triangle`/`makeTriangle`, `Polygon`/`makePolygon`, `Star`/`makeStar`, `Pie`/`makePie`, `Ring`/`makeRing`, `Arrow`/`makeArrow`, `Heart`/`makeHeart`, `Callout`/`makeCallout`, `Spline`/`makeSpline`, `Line`/`makeLine`, `Grid`/`makeGrid`, `Brace`/`makeBrace`, `Cross`/`makeCross`, `Checkmark`/`makeCheckmark`. |
| Hand-drawn shapes | `RoughRect`, `RoughCircle`, `RoughEllipse`, `RoughUnderline` (`roughness`, `seed`). |

Paint props: `stroke` (default `#f8fafc`, none if `fill` set), `fill`, `strokeWidth` (default `6`), `draw` (`0..1` or accessor), `dash`, `cap`, `join`, `style`.

## 4. Headless `nsh-webgpu` `<Canvas>`

`import { Canvas, useCanvasRef } from "nsh-webgpu"` works out of the box with no extra install; `navigator.gpu` and `GPU*` globals are bundled. Hold frame 0 with `delayRender` until `requestDevice` resolves, draw inside an `effect` reading `frame()`, and call `context.present()`:

```tsx
import { effect, signal } from "nsh";
import { continueRender, delayRender, useCurrentFrame } from "nsh-motion";
import { Canvas, useCanvasRef } from "nsh-webgpu";

function ShaderBackdrop() {
  const canvas = useCanvasRef();
  const frame = useCurrentFrame();
  const device = signal<GPUDevice | null>(null);
  const handle = delayRender("webgpu device");
  void navigator.gpu.requestAdapter().then((a) => a!.requestDevice()).then((gpu) => {
    device.set(gpu);
    continueRender(handle);
  });
  let context: GPUCanvasContext | null = null;
  effect(() => {
    const gpu = device(), target = canvas.current, now = frame();
    if (!gpu || !target) return;
    if (!context) {
      context = target.getContext("webgpu")!;
      context.configure({ device: gpu, format: navigator.gpu.getPreferredCanvasFormat(), alphaMode: "premultiplied" });
    }
    drawFrame(gpu, context.getCurrentTexture(), now);
    context.present();
  });
  return <Canvas ref={canvas} style={{ width: 1920, height: 1080 }} />;
}
```

- Preferred format is `rgba8unorm` (`bgra8unorm` and `-srgb` also work). Under `--renderer gpu` on macOS Metal, `rgba8unorm` textures composite zero-copy into Skia Ganesh with zero CPU readback.
- Frames are premultiplied (write alpha `1.0` for opaque shaders). Keep all uniforms strictly functions of `frame()`.

## 5. SkSL `<RuntimeShader>`

Runs custom Skia SkSL (`vec4 main(vec2 fragCoord)`) with arbitrary named `uniform shader` image, SVG, and video frame inputs on both GPU (Metal/Vulkan Ganesh) and CPU software fallback.

| Prop | Type | Notes |
|---|---|---|
| `source` | `string \| (() => string)` | SkSL fragment shader source (`vec4 main(vec2 fragCoord)` returning premultiplied RGBA). |
| `width` / `height` | `number?` | Logical output size in points (defaults to composition `width` / `height`). Scaled by `--scale` with `fragCoord` staying in `0..width`, `0..height`. |
| `uniforms` | `Record<string, number \| string \| number[] \| (() => ...)>?` | Supports `float`, `vec2/3/4`, `mat2/3/4`, `int`, `ivec2/3/4`, arrays, and CSS color strings (converted to RGBA `0..1` for `vec3`/`vec4`). |
| `images` | `Record<string, ImageInput \| (() => ImageInput)>?` | Binds named `uniform shader` children from a path/URL/`data:` URI (`src`), inline SVG (`{ svg, width?, height? }` rasterized with bundled/loaded fonts), or exact video frame (`{ video, time }`). Options: `tile?: "clamp" \| "repeat" \| "mirror" \| "decal"`, `filter?: "linear" \| "nearest"`, `coords?: "output" \| "normalized" \| "pixels"` (default `"output"`). |
| `style` | `StyleProp?` | Optional layout/positioning overrides. |

```tsx
<RuntimeShader
  source={sksl}
  width={1920}
  height={1080}
  uniforms={{ uTime: frame() / 30, uResolution: [1920, 1080], uColor: "#ff4a00" }}
  images={{
    uSource: { src: photo, tile: "clamp", filter: "linear" },
    uMask: { svg: '<svg viewBox="0 0 512 512"><circle cx="256" cy="256" r="200" fill="#fff"/></svg>', width: 512, height: 512 },
    uVideo: { video: clip, time: frame() / 30 },
  }}
/>
```

## 6. Lottie (`Lottie`, `useLottieInfo`, `getLottieInfo`)

| Export | Signature | Notes |
|---|---|---|
| `Lottie` | `<Lottie src? \| data? playbackRate? = 1 loop? = false direction?: "forward"\|"reverse"\|"alternate" from? to? segment? resizeMode? = "contain" colors? style? />` | Plays Bodymovin JSON on the composition clock (`data` works in live preview; `src` loads via renderer and supports embedded image data URIs). `colors` maps `"#rrggbb"` fills/strokes to replacement CSS colors. |
| `useLottieInfo` | `(src: string) => () => LottieInfo \| null` | Returns `{ width, height, fps, frames, duration, markers }` from a file. |
| `getLottieInfo` | `(data: LottieData) => LottieInfo` | Reads header/markers synchronously from imported JSON. |

Supports shape layers, paths, trim paths, repeaters, gradients, parenting, precomps, images, plain text, masks, and track mattes. Refuses expressions, 3D layers, non-normal blend modes, AE effects/layer styles, and `.lottie` archives (unzip to JSON first).
