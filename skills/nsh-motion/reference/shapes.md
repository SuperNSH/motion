# Shapes

Paths, shapes and SVG for NSH Motion, drawn on NSH's `Canvas`. Path geometry is pure TypeScript (`tsx/path.ts`) and the components are in `tsx/shapes.tsx`. Import them from `nsh-motion`.

Geometry props (`cx`, `width`, `sides`, ...) are expressions: NSH re-evaluates them each time it reads the shape, so `width={frame() * 3 + 10}` grows a box, and a value that is invalid on some frame throws on that frame. Animate paint with `draw`, animate a path with `progress`, a `d` accessor such as `d={() => makeCircle({ ... })}`, or `Morph`.

## Exports

Path geometry (`path.ts`). A path is `PathData`: subpaths with a start point, cubic `curves` as `[c1x, c1y, c2x, c2y, x, y]`, and a `closed` flag. Lines are cubics too. A closed subpath ends on its start point. Wherever a `PathInput` is accepted, a string is SVG path data and is parsed once.

| Export | Signature | Purpose |
|---|---|---|
| `parsePath` | `(d: string) => PathData` | SVG path data: M L H V C S Q T A Z, absolute and relative. Throws on bad input, naming the command and the position. |
| `pathLength` | `(path: PathInput) => number` | Arc length. Each curve is sampled at 64 points (a half circle measures 157.098 against 157.080). |
| `pointAtLength` | `(path: PathInput, distance: number) => PathPoint` | The point `distance` along the path, clamped to its ends. A distance at the end of a subpath is that subpath's end. Throws for a path with no segments. |
| `tangentAtLength` | `(path: PathInput, distance: number) => PathTangent` | Unit tangent `dx`, `dy` and `angle` in degrees (y down). |
| `subpath` | `(path: PathInput, from: number, to: number) => PathData` | The part between two lengths. A subpath stays closed only when the range covers it whole. |
| `pathBounds` | `(path: PathInput) => PathBounds` | Tight bounds of the curves, without stroke. Zero box for an empty path. |
| `reversePath` | `(path: PathInput) => PathData` | The same geometry traversed backwards. |
| `transformPath` | `(path: PathInput, matrix: AffineMatrix) => PathData` | Applies `[a, b, c, d, e, f]`, in canvas `transform` order. |
| `catmullRom` | `(points: readonly PathPoint[], options?: CatmullRomOptions) => PathData` | A smooth curve through points. `tension` from 0 (straight) to 1, default 0.5. Repeated consecutive points are dropped. |
| `morphPath` | `(from: PathInput, to: PathInput) => (progress: number) => PathData` | Progress 0 returns `from`, 1 returns `to`, both as the same objects. Contours pair by area. Contours with the same number of curves and the same closedness blend their curves, a closed one taking its best start and direction. Other pairs blend 64 arc-length samples as straight segments. Progress is clamped to 0..1. |
| `cutPath` | `(path: PathInput, length: number) => PathData` | The path from its start to `length`, clamped to the path. |
| `evolvePath` | `(progress: number, path: PathInput) => PathData` | The first `progress` (0..1) of the path's length: draws it on as progress grows. |
| `getSubpaths` | `(path: PathInput) => PathData[]` | Each `M` subpath as its own path. |
| `centerPath` | `(path: PathInput, width: number, height: number) => PathData` | The path moved so its bounds are centred in a `width` by `height` box. |
| `warpPath` | `(path: PathInput, warp: (point) => point, { step? }?) => PathData` | Splits each curve into pieces about `step` long (default 4, at most 256 per curve) and moves every point through `warp`. |
| `interpolatePaths` | `(input: number, inputRange: number[], paths: PathInput[]) => PathData` | Morphs through `paths` with `morphPath` between neighbours, clamped at both ends. |
| `svgPaths` | `(source: string) => SvgPaths` | The viewBox and each shape of an SVG string, with transforms, fill, stroke, stroke width, line cap and line join. Throws for anything unsupported. |
| `scanSvg` | `(source: string) => SvgScan` | The same, returning `{ paths }` or `{ unsupported }` instead of throwing. `Svg` uses it to choose its fallback. |

Components (`shapes.tsx`). Paint props are `stroke`, `fill`, `strokeWidth`, `draw`, `dash`, `cap`, `join` and `style`. Defaults: stroke `#f8fafc` (none when `fill` is set), `strokeWidth` 6, `cap` and `join` round, `fill` none, `draw` 1. `draw` is a number or an accessor, clamped to 0..1.

| Export | Signature | Purpose |
|---|---|---|
| `Path` | `(props: { d: PathInput or () => PathInput } & PathPaint)` | Draws a path. The canvas covers the path's bounds plus one stroke width on each side. `draw` strokes the first part of the length. The fill is painted under the stroke and fades in over the last quarter of the stroke, or with `draw` when there is no stroke. |
| `MotionPath` | `(props: { d: PathInput, progress: number or () => number, orient?: boolean, size?: number, children })` | Centres its children on the point `progress` of the way along `d`. `orient` rotates them to the tangent. `size` is the box they centre in, default 0. |
| `Morph` | `(props: { from: PathInput, to: PathInput, progress: number or () => number } & PathPaint)` | Draws `morphPath(from, to)(progress)`. |
| `Svg` | `(props: { src: string, draw?: number or () => number, width?: number, height?: number, style? })` | Draws an SVG string: each shape strokes in order, and its fill fades in over the end of its stroke. A shape with no stroke fades in with `draw`. `width` or `height` scales it and keeps the aspect ratio. Unsupported SVG renders as a static `Image`, unless `draw` is set, which throws. |
| `Rect` | `(props: RectOptions & ShapePaint)` | `x`, `y`, `width`, `height`, `radius`. |
| `Circle` | `(props: CircleOptions & ShapePaint)` | `cx`, `cy`, `radius`. |
| `Ellipse` | `(props: EllipseOptions & ShapePaint)` | `cx`, `cy`, `radiusX`, `radiusY`. |
| `Triangle` | `(props: TriangleOptions & ShapePaint)` | Isosceles, apex at the top centre of `x`, `y`, `width`, `height`. |
| `Polygon` | `(props: PolygonOptions & ShapePaint)` | Regular, `sides` of at least 3, first vertex at `rotation` (default -90, the top). |
| `Star` | `(props: StarOptions & ShapePaint)` | `points` (default 5), `outerRadius`, `innerRadius` (default half the outer), `rotation`. |
| `Pie` | `(props: PieOptions & ShapePaint)` | A wedge from `startAngle` to `endAngle` in degrees, clockwise from 3 o'clock. Default -90 to 180. A sweep of 360 is a circle. |
| `Ring` | `(props: RingOptions & ShapePaint)` | Annulus from `innerRadius` to `outerRadius`. The hole is reversed, so `fill` leaves it open. |
| `Arrow` | `(props: ArrowOptions & ShapePaint)` | From `from` to `to`, with an open head of `headLength` (24) and `headAngle` (30 degrees). |
| `Heart` | `(props: HeartOptions & ShapePaint)` | `x`, `y`, `size` as the width. |
| `Callout` | `(props: CalloutOptions & ShapePaint)` | A rounded box with a tail to `tail`, which lies below the box. |
| `Spline` | `(props: SplineOptions & ShapePaint)` | Catmull-Rom through `points`, optionally `closed`. |
| `Line` | `(props: LineOptions & ShapePaint)` | Straight from `from` to `to`. |
| `Grid` | `(props: GridOptions & ShapePaint)` | `columns` by `rows` cells, with the outer border. |
| `Brace` | `(props: BraceOptions & ShapePaint)` | A curly brace along `height`, with its tip `width` out; `side` picks which way it points. |
| `Cross` | `(props: CrossOptions & ShapePaint)` | An X of `size` across. |
| `Checkmark` | `(props: CheckmarkOptions & ShapePaint)` | A tick in the box `x`, `y`, `width`, `height`. |
| `RoughRect` | `(props: RectOptions & ShapePaint & RoughOptions)` | `Rect` drawn twice, each pass jittered by `roughness` points (default 2) from `seed`. |
| `RoughCircle` | `(props: CircleOptions & ShapePaint & RoughOptions)` | `Circle`, two jittered passes. |
| `RoughEllipse` | `(props: EllipseOptions & ShapePaint & RoughOptions)` | `Ellipse`, two jittered passes. |
| `RoughUnderline` | `(props: { x, y, width } & ShapePaint & RoughOptions)` | A wavy underline of five jittered points, smoothed. |
| `makeRect` | `(options: RectOptions) => PathData` | The path behind `Rect`. |
| `makeCircle` | `(options: CircleOptions) => PathData` | The path behind `Circle`. |
| `makeEllipse` | `(options: EllipseOptions) => PathData` | The path behind `Ellipse`. |
| `makeTriangle` | `(options: TriangleOptions) => PathData` | The path behind `Triangle`. |
| `makePolygon` | `(options: PolygonOptions) => PathData` | The path behind `Polygon`. |
| `makeStar` | `(options: StarOptions) => PathData` | The path behind `Star`. |
| `makePie` | `(options: PieOptions) => PathData` | The path behind `Pie`. |
| `makeRing` | `(options: RingOptions) => PathData` | The path behind `Ring`. |
| `makeArrow` | `(options: ArrowOptions) => PathData` | The path behind `Arrow`. |
| `makeHeart` | `(options: HeartOptions) => PathData` | The path behind `Heart`. |
| `makeCallout` | `(options: CalloutOptions) => PathData` | The path behind `Callout`. Its bottom edge between the corner radii must be at least 40 wide, or it throws. |
| `makeSpline` | `(options: SplineOptions) => PathData` | The path behind `Spline`. |
| `makeLine` | `(options: LineOptions) => PathData` | The path behind `Line`. |
| `makeGrid` | `(options: GridOptions) => PathData` | The path behind `Grid`. |
| `makeBrace` | `(options: BraceOptions) => PathData` | The path behind `Brace`. |
| `makeCross` | `(options: CrossOptions) => PathData` | The path behind `Cross`. |
| `makeCheckmark` | `(options: CheckmarkOptions) => PathData` | The path behind `Checkmark`. |

Types: `PathPoint`, `PathCurve`, `PathSubpath`, `PathData`, `PathInput`, `AffineMatrix`, `PathBounds`, `PathTangent`, `CatmullRomOptions`, `SvgShape`, `SvgViewBox`, `SvgPaths`, `SvgScan`, `ShapePoint` (`[x, y]`), `PathPaint`, `ShapePaint`, `PathProps`, `MotionPathProps`, `MorphProps`, `SvgProps`, `RoughOptions`, and the `*Options` type of each builder.

## Snippets

Both were rendered with `nsh-motion-dev still` (frame 45 and frame 60).

A stroke that draws on and a star that draws on with it:

```tsx
import { mount } from "nsh";
import { AbsoluteFill, Composition, interpolate, Path, Star, useCurrentFrame } from "nsh-motion";

function Scene() {
  const frame = useCurrentFrame();
  const draw = () => interpolate(frame(), [0, 60], [0, 1], { extrapolateRight: "clamp" });
  return (
    <AbsoluteFill style={{ backgroundColor: "#0f172a" }}>
      <Path
        d="M 200 540 C 500 200 900 880 1200 540 S 1600 200 1720 540"
        stroke="#38bdf8"
        strokeWidth={12}
        cap="round"
        draw={draw}
      />
      <Star cx={960} cy={540} outerRadius={150} stroke="#fde047" fill="#854d0e" strokeWidth={8} draw={draw} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="snippet" width={1920} height={1080} fps={30} durationInFrames={90} component={Scene} />);
```

A child that follows a curve, a morph, and an SVG that draws on:

```tsx
import { mount, View } from "nsh";
import { AbsoluteFill, Composition, interpolate, makeCircle, makeStar, MotionPath, Morph, Svg, useCurrentFrame } from "nsh-motion";

const TRACK = "M 120 800 C 260 480 520 480 640 760 S 1000 1000 1120 700";

function Scene() {
  const frame = useCurrentFrame();
  const progress = () => interpolate(frame(), [0, 120], [0, 1], { extrapolateRight: "clamp" });
  const circle = makeCircle({ cx: 1500, cy: 560, radius: 150 });
  const star = makeStar({ cx: 1500, cy: 560, outerRadius: 170, innerRadius: 74 });
  return (
    <AbsoluteFill style={{ backgroundColor: "#0f172a" }}>
      <MotionPath d={TRACK} progress={progress} orient>
        <View style={{ width: 64, height: 26, borderRadius: 6, backgroundColor: "#facc15" }} />
      </MotionPath>
      <Morph from={circle} to={star} progress={progress} stroke="#fde68a" strokeWidth={8} fill="#f59e0b" />
      <Svg
        src={'<svg viewBox="0 0 24 24"><path d="M4 12l6 6L20 6" stroke="#22d3ee" stroke-width="1.6"/></svg>'}
        width={200}
        draw={progress}
        style={{ position: "absolute", left: 200, top: 120 }}
      />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="snippet-motion" width={1920} height={1080} fps={30} durationInFrames={120} component={Scene} />);
```

## Limits

- Colours are fixed strings.
- `pathLength` samples each curve 64 times, which is an approximation: a half circle measures about 0.01% long.
- Contours with different numbers of curves blend 64 samples as straight segments, so detail finer than about 1/64 of a contour's length is lost and corners are cut by up to one sample spacing. Progress 0 and 1 still return the exact sources.
- The canvas is padded by one stroke width. A miter join that spikes further than that is clipped.
- `Svg` reads a subset of SVG: `svg`, `g`, `path`, `rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`, with `defs`, `title`, `desc` and `metadata` skipped. Paint is `fill`, `stroke`, `stroke-width`, `stroke-linecap`, `stroke-linejoin` and `color` (`currentColor` included), as attributes or in `style`. Transforms are `matrix`, `translate`, `scale`, `rotate`, `skewX` and `skewY`. Anything else (text, use, images, gradients or `url()` paints, opacity, `fill-rule`, `stroke-dasharray`, percentage lengths, a transform in `style`) makes `Svg` fall back to a static `Image`, and `svgPaths` throws. With `draw` set, `Svg` throws instead, because the fallback cannot be drawn on. The static `Image` fallback is NSH's SVG rasteriser, and it did not paint the text of a `<text>` element in the dev build, so draw text with `Text`.
- A fill-only SVG shape has no outline to draw, so it fades in with `draw` instead.
- `dash` takes numbers only; there is no dash offset, because `draw` already moves the start.
