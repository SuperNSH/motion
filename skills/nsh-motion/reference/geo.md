# Geo

`tsx/geo.tsx` draws animated maps and diagrams with NSH's `Canvas`. `tsx/geo-data.ts` holds the country outlines. Import everything from `nsh-motion`. Every frame is a pure function of the frame number: the outlines are decoded once, and a diagram's layout is computed from its props at paint time.

## Data

Country outlines are Natural Earth 1:110m admin-0 countries, which are public domain. `scripts/geo_data.py` writes `tsx/geo-data.ts` from the Natural Earth GeoJSON file (`python3 -I scripts/geo_data.py ne_110m_admin_0_countries.geojson > tsx/geo-data.ts`). The file holds 176 countries, keyed by ISO codes (Somaliland and Kosovo use the non-ISO codes XS and XK; Taiwan is TW), with names and delta-encoded outlines quantised to 0.1 degree, at about 26 KB. The generator takes a code from `ISO_A2`, then `ISO_A2_EH`, and falls back to a table for the few countries with neither. Each ring is unwrapped across the antimeridian, so Russia and Fiji draw on both sides of the map, and the cut itself is never stroked, so the pieces meet without a border line on a flat map or a globe. Polygon holes use the even-odd rule. The pole points of Antarctica are cut from its ring, so no seam runs from the pole on the globe. Antarctica is drawn on the equirectangular, robinson and orthographic projections, and left out of mercator, where it has no useful shape.

Limits: outlines are 110m, so small countries are a few pixels and borders are approximate. Mercator fills the canvas width and shows the latitudes that fit the height around `center`, clipped at 85 degrees. A flat map draws a country only where it lies inside the world, so a canvas wider than the world shows no repeated copies. `MapZoom` to a country code takes the box of that country's largest ring (its mainland or main island), so a country with overseas parts zooms to the main part.

## Themes

Every component takes `theme`: `"dark"` (the default), `"light"`, a `StylePreset`, or a partial `GeoTheme` whose colours are `#rrggbb`. Without `theme`, a `<ThemeProvider>` style applies through `toGeoTheme`. Maps also take `colors`, a partial `GeoTheme` merged over the theme. Any other field throws, naming the component and the field.

## Props shared by the maps

- `projection`: `"equirectangular"` (default), `"mercator"`, `"robinson"` or `"orthographic"`.
- `center`: `[lon, lat]` at the middle of the view (default `[0, 0]`).
- `rotate`: roll of the picture about its centre, in degrees.
- `scale`: zoom on top of the fit to the canvas (default 1).
- `highlight`: country code to a `#rrggbb` colour. `values`: country code to a number, shaded with the theme's `ramp` between the minimum and maximum, or between `domain`. Unknown codes throw.
- `stroke`: border width in points (default 0.7; 0 hides borders). `graticule`: `false`, `true` (every 15 degrees) or a step in degrees.
- `draw`: 0 to 1 (or a function of it) that reveals countries from west to east. Default: eases out over 45 frames of the enclosing sequence.

## Exports

| export | signature | defaults and behaviour |
|---|---|---|
| `GeoTheme` | type | The colours: `ink`, `muted`, `surface`, `line`, `accents`, `ocean`, `land`, `border`, `graticule`, `glow`, `ramp`. |
| `GeoThemeInput` | `"dark" \| "light" \| StylePreset \| Partial<GeoTheme>` | The `theme` prop. |
| `GeoProgress` | `number \| (() => number)` | A progress from 0 to 1; numbers are clamped. |
| `MapProjection` | `"equirectangular" \| "mercator" \| "robinson" \| "orthographic"` | The projections. |
| `MapPoint` | `{ x, y, visible }` | Canvas coordinates; `visible` is false on the far side of a globe. |
| `ProjectOptions` | `{ width, height, projection?, center?, rotate?, scale?, radius? }` | The view for `project`. `radius` is the globe's radius in points. |
| `MapBox` | `[minLon, minLat, maxLon, maxLat]` | A bounding box for `MapZoom`. |
| `MapCurve` | `"great-circle" \| "arc"` | Route shape. |
| `MapView` | `{ width, height, theme, setup }` | What `WorldMap` and `Globe` share with their children. |
| `countryCodes` | `readonly string[]` | The codes of the 176 countries. |
| `countryName`| `countryName(code: string): string` | The name of a code; throws for an unknown code. |
| `WorldMapProps` | type | The props of `WorldMap`. |
| `WorldMap` | `WorldMap(props: { projection?, center?, rotate?, scale?, width?, height?, highlight?, values?, domain?, theme?, colors?, stroke?, graticule?, draw?, children? })` | 960x540. Children (`MapRoute`, `MapPin`, `MapLabel`) are placed on the same view. |
| `GlobeProps` | type | The props of `Globe`. |
| `Globe` | `Globe(props: { size?, spin?, tilt?, rotate?, scale?, graticule?, atmosphere?, highlight?, values?, domain?, theme?, colors?, stroke?, draw?, children? })` | Orthographic. `size` is the sphere's diameter (560). `spin` is the longitude at the centre (0), `tilt` the latitude (15), from -90 to 90. Graticule every 15 degrees; the atmosphere glows by default. Back faces are clipped at the horizon. |
| `MapRouteProps` | type | The props of `MapRoute`. |
| `MapRoute` | `MapRoute(props: { from: [lon, lat], to: [lon, lat], progress?, curve?, dash?, marker?: "plane" \| "dot", color?, width? })` | Must be inside `WorldMap` or `Globe`. Draws a faint full route and the part up to `progress` (default: eases out over 45 frames). `curve: "arc"` lifts the route by a fraction of its length; a route across the antimeridian is measured the short way round, and an antipodal route goes by a meridian. `dash` dashes it. The head gets a plane or a dot. A route across the antimeridian runs to the map's edge on each side. |
| `MapPinProps` | type | The props of `MapPin`. |
| `MapPin` | `MapPin(props: { at: [lon, lat], label?, color?, size?, delay?, progress? })` | Drops onto its point with a bounce over 24 frames starting `delay` frames into the sequence. The label sits above the head, or below the tip when there is no room above. Hidden on the far side of a globe. |
| `MapLabelProps` | type | The props of `MapLabel`. |
| `MapLabel` | `MapLabel(props: { at: [lon, lat], text, color?, size?, delay?, progress? })` | A text label with a dot on its point, fading in over 45 frames after `delay`. |
| `MapZoomProps` | type | The props of `MapZoom`. |
| `MapZoom` | `MapZoom(props: { to: countryCode \| MapBox, at?, durationInFrames?, children? })` | Wrap a `WorldMap` or `Globe`. From frame `at` it moves the centre to the box and scales it to fill the canvas, over `durationInFrames` (60), with an ease in and out. A country code uses the box of its largest ring. |
| `project` | `project(lonlat: [lon, lat], options: ProjectOptions): MapPoint` | The same mapping the maps use. |
| `greatCircle` | `greatCircle(from, to, count: number): [lon, lat][]` | `count + 1` points on the shortest path, from `from` to `to`. |
| `FlowChartNode` | type | `{ id, label, color? }`. |
| `FlowChartEdge` | type | `{ from, to, label? }`, by node id. |
| `FlowChartProps` | type | The props of `FlowChart`. |
| `FlowChart` | `FlowChart(props: { nodes, edges, layout?: "dagre-like" \| "grid", direction?: "TB" \| "LR", width?, height?, progress?, theme? })` | 1280x720. Dagre-like: ranks by longest path, then barycentre ordering. An edge that spans several ranks passes dummy positions in the ranks between, so it routes around the boxes it skips; back edges leave the side of their rank that has no sibling beside them (or the less crowded side) and go round outside the diagram. A self loop throws. Edges stop at the node borders with the arrowhead at the target, and their labels sit at the middle of the edge, drawn over the nodes. Grid: edges run centre to centre and are cut at the borders; an edge may pass under a node between its ends. Nodes appear in rank order; uniform scale to fit. |
| `OrgChartNode` | type | `{ name, title?, color?, children? }`. |
| `OrgChartProps` | type | The props of `OrgChart`. |
| `OrgChart` | `OrgChart(props: { root, width?, height?, progress?, theme? })` | 1280x720. Tidy tree; parents centred over their children; elbow connectors draw in depth order. Cards widen to the longest name or title, up to 320 points. |
| `MindMapNode` | type | `{ label, color?, children? }`. |
| `MindMapProps` | type | The props of `MindMap`. |
| `MindMap` | `MindMap(props: { root, width?, height?, progress?, theme? })` | 1280x720. Root at the centre. The branches share the ring in proportion to their leaves, with room for each label; each child stacks outward from its parent, so labels do not overlap. Boxes are pushed apart until none overlaps, then the whole map, text included, is scaled to fit. The root label takes dark or light ink, whichever contrasts more with its fill. |
| `SankeyNode` | type | `{ id, label, column?, color? }`. Columns default to the longest path from the sources. |
| `SankeyLink` | type | `{ from, to, value }`, value above 0. |
| `SankeyProps` | type | The props of `Sankey`. |
| `Sankey` | `Sankey(props: { nodes, links, width?, height?, progress?, theme? })` | 1280x720. Node heights share one scale; ribbons reveal left to right. Labels in the outer columns are shortened with an ellipsis to fit the margin. Links must not form a cycle, and there must be at least one node. |
| `NetworkNode` | type | `{ id, label?, group?, color? }`. |
| `NetworkEdge` | type | `{ from, to, weight? }`. |
| `NetworkGraphProps` | type | The props of `NetworkGraph`. |
| `NetworkGraph` | `NetworkGraph(props: { nodes, edges, seed?, width?, height?, progress?, theme? })` | 1280x720. A Fruchterman-Reingold layout per connected component, run once from `seed` (default 1) when the component mounts; the components are packed into rows, then overlapping node and label boxes are pushed apart. Nodes reveal by degree; edges after. A self loop or a negative weight throws. |
| `GanttTask` | type | `{ label, start, end, color?, complete? }`, complete from 0 to 1. |
| `GanttProps` | type | The props of `Gantt`. |
| `Gantt` | `Gantt(props: { tasks, domain?, now?, unit?, width?, height?, progress?, theme? })` | 1280x720. Bars grow in row order. Complete outside 0 to 1 throws. Without `complete` a bar is solid; with it, the done part is solid and the rest is faded. Ticks use a nice step; `now` draws a dashed marker. |
| `VennSet` | type | `{ label, items?, color? }`. |
| `VennDiagramProps` | type | The props of `VennDiagram`. |
| `VennDiagram` | `VennDiagram(props: { sets, width?, height?, progress?, theme? })` | 960x640. Two or three sets. Each region's items sit at the point of that region farthest from the circle edges, so an item shared by two sets is drawn in their overlap only. More than six items in one region show five and a count. Set labels take the largest size from 26 down to 16 that fits beside their circle inside the canvas, wrapped to two lines. |
| `PyramidLevel` | type | `{ label, description?, color? }`, top level first. |
| `PyramidProps` | type | The props of `Pyramid`. |
| `Pyramid` | `Pyramid(props: { levels, width?, height?, progress?, theme? })` | 960x640. Bands rise in order; labels sit on the right with leader lines. |
| `CycleDiagramProps` | type | The props of `CycleDiagram`. |
| `CycleDiagram` | `CycleDiagram(props: { steps, center?, active?, width?, height?, progress?, theme? })` | 960x720. Steps on a circle; each arrow runs from one step's box to the next, clockwise. `active` (a number or a function of it) highlights one step. |
| `IsoBar` | type | `{ x, y, height, color?, label? }` on a grid; `height` is in cells. |
| `IsometricProps` | type | The props of `Isometric`. |
| `Isometric` | `Isometric(props: { bars, width?, height?, progress?, theme? })` | 960x640. Bars rise on an isometric floor, drawn back to front; the scale fills the box. A bar's label is drawn with its bar, and skipped when a bar in front covers the label's anchor, so no label shows over a bar that hides it. |

Every component throws on a bad value, naming the component, the prop and the value: an unknown projection, a colour that is not `#rrggbb` (the theme, the per-item colours and the `highlight` colours alike), a country code that is not in `countryCodes`, a bar with no height, a task that ends before it starts, a Gantt `complete` outside 0 to 1, a Globe `tilt` outside -90 to 90, a flow edge from a node to itself, a negative network weight, and a Sankey cycle or empty node list.

`GEO_DATA_UNIT_DEGREES` and `GEO_COUNTRY_DATA` are the packed outlines in `tsx/geo-data.ts`. `geo.tsx` reads them; `nsh-motion` does not re-export them.

## Example: a world map with routes

The first scene of `examples/features/geo.tsx`, which renders to a 15 s, 1920x1080 reel:

```tsx
function WorldScene() {
  const frame = useCurrentFrame();
  return (
    <Stage title="WorldMap, MapRoute, MapPin, MapLabel" detail="Robinson projection with values, a highlight, arc and great-circle routes">
      <View style={{ position: "absolute", left: 80, top: 170, width: 1760, height: 880 }}>
        <WorldMap
          projection="robinson"
          width={1760}
          height={880}
          values={{ US: 4, CA: 2, BR: 3, IN: 5, CN: 6, RU: 3, AU: 2, EG: 1, NG: 4, ID: 3, MX: 2, FR: 3, DE: 3, GB: 2, ZA: 2 }}
          highlight={{ JP: "#f687b3" }}
          draw={() => Math.min(1, frame() / 50)}
          graticule={15}
        >
          <MapRoute from={[-74, 40.7]} to={[-0.12, 51.5]} progress={() => Math.min(1, Math.max(0, (frame() - 10) / 40))} curve="arc" marker="plane" dash />
          <MapRoute from={[139.7, 35.7]} to={[151.2, -33.9]} progress={() => Math.min(1, Math.max(0, (frame() - 25) / 40))} marker="dot" />
          <MapPin at={[-74, 40.7]} label="New York" />
          <MapPin at={[-0.12, 51.5]} label="London" delay={20} />
          <MapPin at={[139.7, 35.7]} label="Tokyo" delay={12} />
          <MapPin at={[151.2, -33.9]} label="Sydney" delay={30} />
          <MapLabel at={[-35, 25]} text="Atlantic" />
          <MapLabel at={[80, -15]} text="Indian Ocean" />
        </WorldMap>
      </View>
    </Stage>
  );
}
```

## Example: a spinning globe

The globe scene from the same file:

```tsx
function GlobeScene() {
  const frame = useCurrentFrame();
  return (
    <Stage title="Globe" detail="Orthographic sphere with back-face hiding, an atmosphere and routes on the front">
      <View style={{ position: "absolute", left: 560, top: 180, width: 800, height: 800 }}>
        <Globe size={680} spin={() => frame() * 1.4 - 40} tilt={22} highlight={{ NZ: "#f6ad55", AU: "#f687b3" }}>
          <MapRoute from={[-0.12, 51.5]} to={[-74, 40.7]} curve="arc" marker="dot" progress={() => Math.min(1, frame() / 50)} />
          <MapPin at={[-0.12, 51.5]} label="London" />
          <MapPin at={[-74, 40.7]} label="New York" />
        </Globe>
      </View>
    </Stage>
  );
}
```

## Verified

`crates/nsh-motion/tests/features/geo.rs` renders stills from `tests/fixtures/geo/` and asserts on pixels: a country's centre lands within 25 points of its coordinates, Russia draws on both edges of the map, a flat map draws no copy of a country outside the world, the far side of a globe is hidden, a zoom grows a country about eight times and centres it, a route and a pin reveal with their progress and delay, a Venn item sits in its own region, a Gantt bar without `complete` is solid, and bad input (an unknown projection, a colour that is not hex, an unknown country code) is rejected by name. It also checks that the country list is unique, two letters per code and within its size budget, and that each export is named on this page. The newer checks cover the seam on a flat map, a network whose clusters spread over the canvas, a flow chart's back edge routed above its rank, Venn labels inside the canvas, a mind map's root in dark ink, a pin label below a pin at the top edge, and the rejected inputs (a Gantt `complete` of 2, a Globe `tilt` of 95, a self loop, a negative weight).
