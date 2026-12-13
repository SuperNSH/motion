# Charts

`tsx/charts.tsx` draws charts with NSH's `Canvas`: one canvas per chart, painted from its props and one progress value. Each chart reads its props inside its paint, so a value computed from the frame (`value={frame() * 1.5}`) redraws on the frame it changes. The same props and frame always give the same pixels. Size is read once when the chart mounts; the row and column count of `Matrix` and `AnimatedTable` also fix its shape. Import everything from `nsh-motion`.

## Common props

Every chart takes these (the first group is what each chart's props type extends):

| prop | type | default | meaning |
|---|---|---|---|
| `width`, `height` | number | per chart, see the table below | Size in points, read at mount. A chart whose plot would be under 40 points throws, naming the chart. |
| `title`, `subtitle`, `caption` | string | none | Heading, line under it, and a note at the bottom left. |
| `theme` | `"light" \| "dark" \| StylePreset \| CustomChartPalette` | the `<ThemeProvider>` style, else `"dark"` | Ink, categorical colors and font. A palette's `mode` picks the base inks it overrides; its colors are `#rrggbb`. Other values throw. See `reference/styles.md`. |
| `progress` | number or `() => number` | eases out over 45 frames | 0 to 1. A number outside 0 to 1 is clamped; NaN or infinity throws. |
| `valueFormat` | `NumberFormat` | `formatNumber` defaults | How values are written. |
| `legend` | boolean | on for two or more series | Series names with their colors under the heading. |

`NumberFormat` is `{ decimals?, compact?, prefix?, suffix?, percent? }`: `decimals` digits (unset: up to two, trailing zeros dropped); `compact` writes 1.2K, 3.4M, 5.6B, 7.8T and moves to the next unit when rounding would print 1,000 of the current one (999,999 is 1M); `percent` multiplies by 100 and adds %; `prefix` and `suffix` wrap the number (a negative sign goes before the prefix). Axis ticks and value labels use the same decimals as the tick step, so 0.00001 steps print 0.00001 rather than 0.

## Progress

Each chart runs its entrance from `progress`. Without a prop it is `easeOutCubic(frame / 45)`, read from the chart's own sequence. A number or an accessor is used as it is, so the chart can be driven by any curve. Parts of a chart (bars, points, slices, rows) start in order across the first 40 percent of the progress and each takes the remaining 60 percent, so every part is finished at 1. `progress={1}` is the static chart: the tests check it against the default after 45 frames, and against an accessor that returns 1.

## Exports

| export | signature | defaults and behaviour |
|---|---|---|
| `formatNumber` | `formatNumber(value: number, format?: NumberFormat): string` | NaN and infinity print as an en dash. Groups thousands with commas. |
| `BarChart` | `BarChart(props: { categories: string[]; series: ChartSeries[]; orientation?: "vertical" \| "horizontal"; layout?: "grouped" \| "stacked"; domain?: [number, number]; valueLabels?: boolean } & ChartBaseProps)` | 960x540. Grouped by default; stacked segments sum and the total is labelled. Values below zero hang from the zero line; NaN is a gap. Value labels default on when there are 24 bars or fewer (categories times series, or categories when stacked); a label that would overlap one already drawn, or a category label, is dropped. Value-axis ticks fit the plot's measured width (horizontal bars) or height (vertical bars). A horizontal bar with a negative minimum leaves room for its label beside the category names. Category labels wrap to two lines, and when they do not fit they show every nth category with a tick at each. A value outside `domain` throws. |
| `LineChart` | `LineChart(props: { categories: string[]; series: ChartSeries[]; curve?: "linear" \| "smooth"; domain?: [number, number]; valueLabels?: boolean; endLabels?: boolean } & ChartBaseProps)` | 960x540. `smooth` is a monotone spline, so it never overshoots the data. NaN breaks the line. Markers up to 40 points. End names on up to four series, pushed apart so they never overlap. Value labels drop when they would overlap. Category labels thin out like the bar chart's. A value outside `domain` throws. |
| `AreaChart` | `AreaChart(props: LineChartProps & { stacked?: boolean })` | 960x540. Filled to zero; stacked areas fill between the running totals. NaN counts as zero when stacked. |
| `Sparkline` | `Sparkline(props: { values: number[]; width?: number; height?: number; color?: string; theme?: ChartTheme; progress?: ChartProgress; area?: boolean })` | 240x64. No axes, no labels. NaN breaks the line. |
| `ScatterChart` | `ScatterChart(props: { series: ChartScatterSeries[]; xDomain?: [number, number]; yDomain?: [number, number] } & ChartBaseProps)` | 960x540. Each series pops in with its own stagger. Points with NaN coordinates are skipped. |
| `PieChart` | `PieChart(props: { data: ChartDatum[]; donut?: boolean \| number } & ChartBaseProps)` | 960x540. Slices start at 12 o'clock. A negative value throws; NaN counts as zero; all-zero throws. `donut` true is a 0.6 hole, a number is the hole's fraction of the radius. The total sits in the hole when the hole is at least 56 points. Slices of 8 percent or more show their share. The legend sits beside the pie when that gives the larger pie, and below it otherwise. A pie under 120 points across throws with the size it has room for. A slice's percent shows only when its arc and, for a donut, its ring are wide enough to hold the text. |
| `RaceChart` | `RaceChart(props: { keyframes: Record<string, number>[]; periods?: string[]; top?: number; stepFrames?: number; colors?: Record<string, string> } & ChartBaseProps)` | 1280x720. Entities are the keys in first-seen order. Colors go to the eight entities with the highest peak among those that reach the top N; the rest draw in neutral gray. Bars re-rank continuously as values cross. A missing value counts as zero; a negative value throws. Default progress plays one keyframe gap per `stepFrames` (45). `periods` must have one label per keyframe. |
| `Gauge` | `Gauge(props: { value: number; min?: number; max?: number; color?: string; label?: string } & ChartBaseProps)` | 480x340. A half-circle sweep from min to value. Values outside min..max throw. Integer values by default. |
| `ProgressRing` | `ProgressRing(props: { value: number; size?: number; thickness?: number; color?: string; label?: string; theme?: ChartTheme; progress?: ChartProgress; valueFormat?: NumberFormat })` | A square of `size` (240). `value` is a fraction from 0 to 1; anything else throws. Shows the percent unless `label` is set. |
| `RadarChart` | `RadarChart(props: { axes: string[]; series: ChartSeries[]; max?: number } & ChartBaseProps)` | 960x640. At least three axes. Rings come from a nice scale to the largest value, or to `max`. NaN counts as zero. A negative value, or one above `max`, throws. A radar under 120 points across throws. |
| `Heatmap` | `Heatmap(props: { rows: string[]; columns: string[]; values: number[][]; mode?: "sequential" \| "diverging"; domain?: [number, number]; center?: number; cellLabels?: boolean } & ChartBaseProps)` | 960x640. Sequential is the blue ramp, diverging runs blue to gray to red around `center` (0). NaN is an empty dashed cell. Cell values are written up to 60 cells. Row and column labels thin out when they do not fit. A value outside `domain` throws. A key shows the scale, kept inside the chart. |
| `Treemap` | `Treemap(props: { data: ChartDatum[] } & ChartBaseProps)` | 960x540. Squarified layout, largest first. Zero-value items are not drawn. Labels on cells large enough to hold them. |
| `Funnel` | `Funnel(props: { stages: ChartDatum[] } & ChartBaseProps)` | 960x540. Widths relative to the largest stage, colored by an ordinal blue ramp. Shows each stage's share of the one before in a column that widens to fit it. |
| `AnimatedTable` | `AnimatedTable(props: { columns: AnimatedTableColumn[]; rows: (string \| number)[][]; rowHeight?: number } & Omit<ChartBaseProps, "height">)` | 960 wide, height from the rows. Rows fade and rise in order; numbers count up. Numbers align right unless a column sets `align`. A row whose length differs from the columns throws. |
| `Axes` | `Axes(props: { x: [number, number]; y: [number, number]; grid?: boolean } & ChartBaseProps)` | 960x640. The axes grow out of the origin. Ticks come from a nice scale over the given range, with fewer ticks when their labels would collide; the left margin grows to the widest y label. The origin is clamped to the plot edge when zero is outside it. |
| `FunctionPlot` | `FunctionPlot(props: { fn: (x: number) => number; x?: [number, number]; y?: [number, number]; draw?: boolean; color?: string; grid?: boolean; samples?: number } & ChartBaseProps)` | 960x640. `x` defaults to -5..5; `y` defaults to the 2nd to 98th percentile of samples, padded. Adaptive sampling refines where the curve bends; NaN, infinity and sharp jumps (poles) split the line. `draw` false shows the whole curve at once. |
| `ParametricPlot` | `ParametricPlot(props: { fn: (t: number) => [number, number]; t?: [number, number]; x?: [number, number]; y?: [number, number]; color?: string; grid?: boolean; samples?: number } & ChartBaseProps)` | 960x640. `t` defaults to 0..2π. The curve reveals by its length. |
| `VectorField` | `VectorField(props: { field: (x: number, y: number) => [number, number]; x?: [number, number]; y?: [number, number]; columns?: number; rows?: number } & ChartBaseProps)` | 960x640. Arrows centered on a grid (16 by 10), colored by magnitude, longest arrow at 90 percent of a cell. Arrows grow in raster order. |
| `NumberLine` | `NumberLine(props: { min: number; max: number; points?: NumberLinePoint[]; interval?: [number, number]; color?: string } & ChartBaseProps)` | 1280x240. Points outside min..max throw. Open points are hollow. `interval` is a thick bar between two values, drawn over the axis. |
| `Matrix` | `Matrix(props: { rows: (number \| string)[][]; cellWidth?: number; cellHeight?: number; cellFormat?: NumberFormat } & Omit<ChartBaseProps, "width" \| "height">)` | Sized from its cells (120 by 96 by default). Rows must be the same length. |
| `FlowDiagram` | `FlowDiagram(props: { nodes: FlowNode[]; edges: FlowEdge[]; direction?: "horizontal" \| "vertical"; nodeWidth?: number; nodeHeight?: number } & ChartBaseProps)` | 1280x640. Nodes are layered by their longest path; edges that close a cycle loop back below (or beside) the layers. Edges draw on in order. Duplicate ids, edges to unknown ids and self-loops throw. Layers that do not fit the chart throw with the size they need. |

Types exported with them: `ChartTheme`, `ChartProgress`, `NumberFormat`, `ChartSeries`, `ChartDatum`, `ChartPoint`, `ChartScatterSeries`, `ChartBaseProps`, and each chart's `…Props` type.

Color: series, slices and items take the eight categorical slots in order. A ninth without its own `color` throws; it is never a generated hue. `RaceChart` is the exception: its eight slots go to the entities with the highest peak among those that reach the top N, and the rest draw in neutral gray. Explicit colors are `#rrggbb` hex strings; named colors and `rgb()` throw with the value they were given. Status colors are not used.

## Snippets

These ran with `nsh-motion still` at frame 80. The first is a report; it renders a bar chart with a negative value, a line with a gap, and a gauge with a formatted value:

```tsx
import { mount, View } from "nsh";
import { AbsoluteFill, BarChart, Composition, Gauge, LineChart } from "nsh-motion";

function Report() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#05070d" }}>
      <View style={{ position: "absolute", left: 40, top: 40 }}>
        <BarChart
          width={860}
          height={560}
          title="Signups by quarter"
          subtitle="Thousands, 2025"
          categories={["Q1", "Q2", "Q3", "Q4"]}
          series={[
            { name: "Organic", values: [42, 48, 39, 61] },
            { name: "Paid", values: [18, 22, -4, 30] },
          ]}
          caption="Q3 paid spend was paused for a week."
        />
      </View>
      <View style={{ position: "absolute", left: 960, top: 40 }}>
        <LineChart
          width={860}
          height={360}
          title="Weekly active devices"
          categories={["W1", "W2", "W3", "W4", "W5"]}
          series={[{ name: "Mobile", values: [3, 5, NaN, 8, 9] }, { name: "Web", values: [4, 4, 5, 6, 7] }]}
          curve="smooth"
          valueLabels
        />
      </View>
      <View style={{ position: "absolute", left: 1040, top: 560 }}>
        <Gauge width={400} height={380} title="Uptime" value={99.2} min={95} max={100} valueFormat={{ decimals: 1, suffix: "%" }} />
      </View>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="report" width={1920} height={1080} fps={30} durationInFrames={90} component={Report} />);
```

The second drives a function plot from the frame with an accessor, next to a race:

```tsx
import { mount, View } from "nsh";
import { AbsoluteFill, Composition, FunctionPlot, RaceChart, useCurrentFrame } from "nsh-motion";

function Race() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#05070d" }}>
      <View style={{ position: "absolute", left: 40, top: 40 }}>
        <RaceChart
          width={900}
          height={620}
          title="Bar race"
          periods={["2021", "2022", "2023"]}
          stepFrames={30}
          top={4}
          keyframes={[
            { Atlas: 40, Brook: 52, Cedar: 18, Delta: 30 },
            { Atlas: 58, Brook: 49, Cedar: 35, Delta: 33 },
            { Atlas: 61, Brook: 60, Cedar: 47, Delta: 52 },
          ]}
        />
      </View>
      <View style={{ position: "absolute", left: 980, top: 40 }}>
        <FunctionPlot
          width={900}
          height={620}
          title="Sine, drawn with the frame"
          fn={(x: number) => Math.sin(x)}
          x={[-6.5, 6.5]}
          y={[-1.5, 1.5]}
          progress={() => Math.min(1, frame() / 60)}
        />
      </View>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="race" width={1920} height={1080} fps={30} durationInFrames={90} component={Race} />);
```

## Limits

- No axis titles: put units in the subtitle.
- No TeX or formulas; `Matrix` shows numbers and text only.
- Text uses the font stack `system-ui`; a render resolves it against the registered and bundled fonts, and `--system-fonts` adds the machine's own.
- Stacked bars label the net total only, not each segment.
- Radar, race and pie treat NaN as zero; cartesian charts show it as a gap.
- Eight categorical colors per chart; a pie or treemap with more items needs explicit colors, and a race greys out the rest.
- Pole detection is a heuristic: a steep but continuous curve can split where it is steep enough to look like a jump.
- Large data (thousands of points) is not the target: markers and labels are capped, but every point is drawn each frame, and the chart's model is rebuilt on every frame.
- A chart's size and, for `Matrix` and `AnimatedTable`, its row or column count are read at mount; the values inside are read every frame.
