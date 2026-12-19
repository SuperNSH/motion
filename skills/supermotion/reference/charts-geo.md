# Charts, World Maps, Globes & Diagrams

Animated data visualizations, geographic maps/globes, and structured diagrams painted on NSH's `Canvas`. Every component reads reactive props per frame, inherits `<ThemeProvider>` automatically, and produces deterministic frames.

## 1. Charts

Common props (`ChartBaseProps`): `width`, `height` (read at mount; plot must be `>= 40 pt`), `title`, `subtitle`, `caption`, `theme` (`"light" | "dark" | StylePreset | CustomChartPalette`, defaults to `<ThemeProvider>` else `"dark"`), `progress` (`number | () => number` in `0..1`, default `easeOutCubic(frame / 45)`), `valueFormat` (`NumberFormat`), and `legend` (default `true` for 2+ series).

- `NumberFormat`: `{ decimals?, compact?, prefix?, suffix?, percent? }`. `compact` formats `1.2K`, `3.4M`, `5.6B`, `7.8T`.
- Series take up to 8 categorical slots (`theme.palette.series` under `<ThemeProvider>`); a 9th series/slice without explicit `#rrggbb` `color` throws. Named CSS colors and `rgb()` throw on chart colors.
- Compact responsive layout: size charts explicitly (`width`, `height`) to match your grid cell; state the takeaway in `title`, put units in `subtitle`, and hold `>= 3 s` after `progress` reaches `1`.

### Chart Exports

| Export | Key Props | Default Size & Behaviour |
|---|---|---|
| `formatNumber` | `(value: number, format?: NumberFormat) => string` | Comma grouping; `NaN`/`Infinity` -> en dash. |
| `BarChart` | `categories, series, orientation?: "vertical" \| "horizontal", layout?: "grouped" \| "stacked", domain?, valueLabels?` | `960x540`. Grouped or stacked; negative bars hang below 0; `NaN` leaves a gap; auto-thins overlapping labels. |
| `LineChart` | `categories, series, curve?: "linear" \| "smooth", domain?, valueLabels?, endLabels?` | `960x540`. `smooth` uses a monotone spline (zero overshoot); `NaN` breaks line; collision-free end labels up to 4 series. |
| `AreaChart` | `LineChartProps & { stacked?: boolean }` | `960x540`. Fills to 0 or between stacked totals (`NaN` = 0 when stacked). |
| `Sparkline` | `values, width? = 240, height? = 64, color?, theme?, progress?, area?` | `240x64`. Minimal inline trendline without axes. |
| `ScatterChart` | `series: ChartScatterSeries[], xDomain?, yDomain?` | `960x540`. Staggered point pop-in; `NaN` points skipped. |
| `PieChart` | `data: ChartDatum[], donut?: boolean \| number` | `960x540`. Starts at 12 o'clock; `donut={true}` is `0.6` hole; total prints inside holes `>= 56 pt`; min 120 pt diameter. |
| `RaceChart` | `keyframes: Record<string, number>[], periods?, top?, stepFrames? = 45, colors?` | `1280x720`. Continuous re-ranking across keyframes; top 8 peak entities get categorical colors, rest neutral gray. |
| `Gauge` | `value, min?, max?, color?, label?` | `480x340`. Half-circle sweep (`value` outside `min..max` throws). |
| `ProgressRing` | `value (0..1), size? = 240, thickness?, color?, label?, theme?, progress?, valueFormat?` | Square `size`; displays percent unless `label` set. |
| `RadarChart` | `axes (>= 3), series, max?` | `960x640`. Nice scale rings; min 120 pt diameter. |
| `Heatmap` | `rows, columns, values: number[][], mode?: "sequential" \| "diverging", domain?, center? = 0, cellLabels?` | `960x640`. `NaN` draws dashed empty cell; values written up to 60 cells. |
| `Treemap` | `data: ChartDatum[]` | `960x540`. Squarified layout, largest first; zero values skipped. |
| `Funnel` | `stages: ChartDatum[]` | `960x540`. Ordinal blue ramp with step-over-step conversion column. |
| `AnimatedTable` | `columns: AnimatedTableColumn[], rows: (string \| number)[][], rowHeight?` | `960` wide (height from rows; row/column counts fixed at mount). Numbers count up and right-align. |
| `Axes` | `x: [number, number], y: [number, number], grid?` | `960x640`. Origin-clamped axes with auto-spaced ticks. |
| `FunctionPlot` | `fn: (x) => number, x? = [-5, 5], y?, draw? = true, color?, grid?, samples?` | `960x640`. Adaptive sampling splits at `NaN`, `Infinity`, and poles. |
| `ParametricPlot` | `fn: (t) => [x, y], t? = [0, 2π], x?, y?, color?, grid?, samples?` | `960x640`. Arc-length reveal. |
| `VectorField` | `field: (x, y) => [dx, dy], x?, y?, columns? = 16, rows? = 10` | `960x640`. Magnitude-colored arrows growing in raster order. |
| `NumberLine` | `min, max, points?, interval?, color?` | `1280x240`. Open/closed points + thick interval bar. |
| `Matrix` | `rows: (number \| string)[][], cellWidth? = 120, cellHeight? = 96, cellFormat?` | Auto-sized from cell grid (counts fixed at mount). |
| `FlowDiagram` | `nodes: FlowNode[], edges: FlowEdge[], direction?: "horizontal" \| "vertical", nodeWidth?, nodeHeight?` | `1280x640`. Longest-path layered graph; back-edges loop outside; self-loops throw. |

Types: `ChartTheme`, `ChartProgress`, `NumberFormat`, `ChartSeries`, `ChartDatum`, `ChartPoint`, `ChartScatterSeries`, `ChartBaseProps`, and `*Props` per chart.

```tsx
<BarChart
  width={860}
  height={460}
  title="Render throughput by backend"
  subtitle="Frames per second, 1080p"
  categories={["CPU 1x", "CPU 8x", "Metal GPU"]}
  series={[{ name: "FPS", values: [18, 92, 310] }]}
  valueLabels
/>
```

## 2. World Maps & Spinning Globes

Country outlines use public-domain Natural Earth 1:110m data (`tsx/geo-data.ts`: `GEO_DATA_UNIT_DEGREES`, `GEO_COUNTRY_DATA`, 176 countries keyed by ISO A2 plus `TW`, `XS`, `XK`) plus built-in microstate point hubs (`GEO_MICROSTATE_DATA`: `GeoMicrostate` entries such as `SG`, `HK`, `MT`, `BH`, `MC`, drawn automatically as hub dots when passed in `highlight` or `values`). Antimeridian rings unwrap seamlessly without vertical seam lines.

Shared map props: `projection` (`"equirectangular" | "mercator" | "robinson" | "orthographic"`), `center` (`[lon, lat]`), `rotate` (degrees), `scale` (default `1`), `highlight` (`Record<code, "#rrggbb">`), `values` (`Record<code, number>`), `domain`, `theme` (`"dark" | "light" | StylePreset | Partial<GeoTheme>`, inherits `<ThemeProvider>`), `colors` (merged over theme), `stroke` (default `0.7`), `graticule` (`boolean | degrees`), `draw` (`0..1` or accessor, default west-to-east over 45 f).

| Export | Signature / Props | Notes |
|---|---|---|
| `WorldMap` | `projection?, center?, rotate?, scale?, width? = 960, height? = 540, highlight?, values?, domain?, theme?, colors?, stroke?, graticule?, draw?, children?` | Flat world map; wraps `MapRoute`, `MapPin`, `MapLabel`. Unknown country code or non-`#rrggbb` color throws. |
| `Globe` | `size? = 560, spin? = 0, tilt? = 15 (-90..90), rotate?, scale?, graticule? = 15, atmosphere? = true, highlight?, values?, domain?, theme?, colors?, stroke?, draw?, children?` | Orthographic sphere with back-face horizon culling and optional atmospheric glow. |
| `MapRoute` | `from: [lon, lat], to: [lon, lat], progress?, curve?: "great-circle" \| "arc", dash?, marker?: "plane" \| "dot", color?, width?` | Child of `WorldMap`/`Globe`. Handles antimeridian crossings cleanly. |
| `MapPin` | `at: [lon, lat], label?, color?, size?, delay?, progress?` | Bouncing drop pin (24 f); flips label below tip near top edge; hides on far side of globe. |
| `MapLabel` | `at: [lon, lat], text, color?, size?, delay?, progress?` | Fading dot + text label. |
| `MapZoom` | `to: countryCode \| MapBox, at?, durationInFrames? = 60, children?` | Wraps `WorldMap`/`Globe` to smoothly center & zoom into a country's main polygon or `[minLon, minLat, maxLon, maxLat]`. |
| `countryCodes` | `readonly string[]` | All 176 country codes + microstate hub codes (`SG`, `HK`, etc.). |
| `countryName` | `(code: string) => string` | Display name for code; throws if unknown. |
| `project` | `(lonlat: [lon, lat], options: ProjectOptions) => MapPoint` | Same projection math (`{ x, y, visible }`) used by maps. |
| `greatCircle` | `(from, to, count: number) => [lon, lat][]` | `count + 1` shortest-path waypoints. |

```tsx
<WorldMap
  projection="robinson"
  width={960}
  height={520}
  highlight={{ US: "#38bdf8", GB: "#38bdf8", SG: "#f59e0b", JP: "#38bdf8" }}
  graticule={15}
>
  <MapRoute from={[-74, 40.7]} to={[103.8, 1.35]} curve="arc" marker="dot" progress={() => Math.min(1, frame() / 45)} />
  <MapPin at={[103.8, 1.35]} label="Singapore" delay={20} />
</WorldMap>
```

## 3. Structured Diagrams

All diagrams take `width`, `height`, `progress` (`number | () => number`), and `theme` (`GeoThemeInput`, inherits `<ThemeProvider>`). Colors must be `#rrggbb`.

| Export | Key Props | Default Size & Behaviour |
|---|---|---|
| `FlowChart` | `nodes: FlowChartNode[], edges: FlowChartEdge[], layout?: "dagre-like" \| "grid", direction?: "TB" \| "LR"` | `1280x720`. Longest-path ranks + barycentre ordering + edge routing around skipped ranks; self-loops throw. |
| `OrgChart` | `root: OrgChartNode` (`{ name, title?, color?, children? }`) | `1280x720`. Tidy tree with elbow connectors in depth order; cards widen up to 320 pt. |
| `MindMap` | `root: MindMapNode` (`{ label, color?, children? }`) | `1280x720`. Radial leaf-weighted layout with collision resolution and auto-contrast root ink. |
| `Sankey` | `nodes: SankeyNode[], links: SankeyLink[]` (`value > 0`) | `1280x720`. Left-to-right ribbon reveal; cycles or empty nodes throw. |
| `NetworkGraph` | `nodes: NetworkNode[], edges: NetworkEdge[], seed? = 1` | `1280x720`. Seeded Fruchterman-Reingold per connected component + label collision push; negative weight or self-loop throws. |
| `Gantt` | `tasks: GanttTask[]` (`{ label, start, end, color?, complete? }`), `domain?, now?, unit?` | `1280x720`. Row-ordered bars with dashed `now` marker (`complete` in `0..1`). |
| `VennDiagram` | `sets: VennSet[]` (2 or 3 sets: `{ label, items?, color? }`) | `960x640`. Places shared items in exact overlap regions (caps at 5 + count); auto-fits set labels inside canvas. |
| `Pyramid` | `levels: PyramidLevel[]` (top first: `{ label, description?, color? }`) | `960x640`. Rising bands with right-aligned leader labels. |
| `CycleDiagram` | `steps, center?, active?: number \| (() => number)` | `960x720`. Clockwise circular steps with reactive `active` highlight. |
| `Isometric` | `bars: IsoBar[]` (`{ x, y, height, color?, label? }`) | `960x640`. Back-to-front isometric bar grid; hides occluded labels automatically. |

Types: `GeoTheme`, `GeoThemeInput`, `GeoProgress`, `MapProjection`, `MapPoint`, `ProjectOptions`, `MapBox`, `MapCurve`, `MapView`, `GeoMicrostate`, `WorldMapProps`, `GlobeProps`, `MapRouteProps`, `MapPinProps`, `MapLabelProps`, `MapZoomProps`, `FlowChartNode`, `FlowChartEdge`, `FlowChartProps`, `OrgChartNode`, `OrgChartProps`, `MindMapNode`, `MindMapProps`, `SankeyNode`, `SankeyLink`, `SankeyProps`, `NetworkNode`, `NetworkEdge`, `NetworkGraphProps`, `GanttTask`, `GanttProps`, `VennSet`, `VennDiagramProps`, `PyramidLevel`, `PyramidProps`, `CycleDiagramProps`, `IsoBar`, `IsometricProps`.
