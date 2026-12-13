# Genre: data story

A data video makes one claim and shows the evidence. The number is the hero; the chart is the proof.

## Start

`nsh-motion init --template stats` (counted numbers), `--template chart` (bars and a stat card) or
`--template bar-race` (ranked series over time). Styles with a clear series palette read best:
`signal-magazine`, `swiss-precision`, `risograph-cobalt`. Under `<ThemeProvider>` the charts take
`theme.palette.series` for their categories.

## Pick the chart

| Claim | Chart | Note |
|---|---|---|
| One number changed | `Counter`, `StatCard`, `NumberWheel` | Count up over 40 to 60 frames, then hold |
| Values compared | `BarChart` | Sort by value; highlight one bar with the accent |
| Change over time | `LineChart`, `AreaChart`, `Sparkline` | Draw the line over 45 to 90 frames |
| Rank over time | `RaceChart` | 45 to 75 frames per period |
| Share of a whole | `PieChart`, `Treemap` | At most 6 slices; group the rest as "Other" |
| Progress to a goal | `Gauge`, `ProgressRing` | Show the goal value as text |
| Two variables | `ScatterChart` | Label the 1 to 3 points the story is about |
| Stages that lose volume | `Funnel`, `FlowDiagram` | Show the drop as a percentage |
| Place | `reference/geo.md` maps | One region highlighted at a time |

## Craft

- State the claim as the title of the chart: "Renders tripled in six months", not "Renders by month".
- Highlight one series or bar in `palette.accent`; draw the rest in `palette.inkMuted` or the series colours at
  reduced weight.
- Label values directly on the bars or line ends; drop the legend when there is one series.
- Round to what the viewer needs: 2 significant figures in a title, exact values only in a table.
- Animate the data into place, then hold for at least 3 s. A chart that is still moving cannot be read.
- Cite the source in a label-sized line at the bottom: `theme.typography.scale.label`.

## Checks

- At 1920 by 1080 axis labels are at least 22 points and value labels at least 26.
- Bars start at zero; a cut axis is labelled as such.
- The highlighted value passes 3:1 contrast against the ground (`MOTION_W006` flags opaque text that does not).
