import { mount, View } from "nsh";
import {
  AbsoluteFill,
  AnimatedTable,
  AreaChart,
  Axes,
  BarChart,
  Composition,
  FlowDiagram,
  FunctionPlot,
  Funnel,
  Gauge,
  Heatmap,
  LineChart,
  Matrix,
  NumberLine,
  ParametricPlot,
  PieChart,
  ProgressRing,
  RaceChart,
  RadarChart,
  ScatterChart,
  Sparkline,
  Treemap,
  VectorField,
} from "supermotion";

type Props = { progress: number | null; accessor: boolean };

function At(props: { column: number; row: number; children?: unknown }) {
  return <View style={{ position: "absolute", left: props.column * 560, top: props.row * 360 }}>{props.children}</View>;
}

function Scene(props: Props) {
  const progress = () => props.progress ?? undefined;
  const animated = props.accessor ? () => 1 : undefined;
  return (
    <AbsoluteFill>
      <At column={0} row={0}>
        <BarChart
          width={560}
          height={360}
          title="Bars"
          categories={["a", "b"]}
          series={[{ name: "x", values: [3, -2] }, { name: "y", values: [1, 4] }]}
          progress={props.accessor ? animated : progress()}
        />
      </At>
      <At column={1} row={0}>
        <LineChart
          width={560}
          height={360}
          title="Lines"
          categories={["a", "b", "c"]}
          series={[{ name: "x", values: [1, NaN, 3] }]}
          progress={props.accessor ? animated : progress()}
        />
      </At>
      <At column={2} row={0}>
        <AreaChart
          width={560}
          height={360}
          title="Area"
          stacked
          categories={["a", "b"]}
          series={[{ name: "x", values: [1, 2] }, { name: "y", values: [2, 1] }]}
          progress={props.accessor ? animated : progress()}
        />
      </At>
      <At column={3} row={0}>
        <PieChart
          width={540}
          height={380}
          title="Pie"
          donut
          data={[{ label: "a", value: 2 }, { label: "b", value: 1 }]}
          progress={props.accessor ? animated : progress()}
        />
      </At>
      <At column={0} row={1}>
        <ScatterChart
          width={560}
          height={360}
          title="Scatter"
          series={[{ name: "x", points: [{ x: -1, y: 2 }, { x: 3, y: -4 }] }]}
          progress={props.accessor ? animated : progress()}
        />
      </At>
      <At column={1} row={1}>
        <RaceChart
          width={560}
          height={360}
          title="Race"
          keyframes={[{ a: 1, b: 2 }, { a: 3, b: 2 }]}
          progress={props.accessor ? animated : progress()}
        />
      </At>
      <At column={2} row={1}>
        <Sparkline
          values={[1, NaN, 4, 2]}
          width={560}
          height={360}
          area
          progress={props.accessor ? animated : progress()}
        />
      </At>
      <At column={3} row={1}>
        <Gauge width={560} height={360} title="Gauge" value={40} progress={props.accessor ? animated : progress()} />
      </At>
      <At column={0} row={2}>
        <ProgressRing size={240} value={0.4} progress={props.accessor ? animated : progress()} />
      </At>
      <At column={1} row={2}>
        <RadarChart
          width={560}
          height={360}
          title="Radar"
          axes={["a", "b", "c"]}
          series={[{ name: "x", values: [1, 2, 3] }]}
          progress={props.accessor ? animated : progress()}
        />
      </At>
      <At column={2} row={2}>
        <Heatmap
          width={560}
          height={360}
          title="Heat"
          rows={["r"]}
          columns={["a", "b"]}
          values={[[1, NaN]]}
          progress={props.accessor ? animated : progress()}
        />
      </At>
      <At column={3} row={2}>
        <Treemap
          width={560}
          height={360}
          title="Tree"
          data={[{ label: "a", value: 3 }, { label: "b", value: 1 }]}
          progress={props.accessor ? animated : progress()}
        />
      </At>
      <At column={0} row={3}>
        <Funnel
          width={560}
          height={360}
          title="Funnel"
          stages={[{ label: "a", value: 5 }, { label: "b", value: 2 }]}
          progress={props.accessor ? animated : progress()}
        />
      </At>
      <At column={1} row={3}>
        <AnimatedTable
          width={560}
          title="Table"
          columns={[{ label: "k" }, { label: "v" }]}
          rows={[["a", 1], ["b", 2]]}
          progress={props.accessor ? animated : progress()}
        />
      </At>
      <At column={2} row={3}>
        <Axes
          width={560}
          height={360}
          title="Axes"
          x={[-2, 2]}
          y={[-1, 1]}
          progress={props.accessor ? animated : progress()}
        />
      </At>
      <At column={3} row={3}>
        <FunctionPlot
          width={560}
          height={360}
          title="Fn"
          fn={(x: number) => Math.sin(x)}
          x={[-3, 3]}
          y={[-1, 1]}
          progress={props.accessor ? animated : progress()}
        />
      </At>
      <At column={0} row={4}>
        <ParametricPlot
          width={560}
          height={360}
          title="Param"
          fn={(t: number) => [Math.cos(t), Math.sin(2 * t)]}
          progress={props.accessor ? animated : progress()}
        />
      </At>
      <At column={1} row={4}>
        <VectorField
          width={560}
          height={360}
          title="Field"
          field={(x: number, y: number) => [-y, x]}
          progress={props.accessor ? animated : progress()}
        />
      </At>
      <At column={2} row={4}>
        <NumberLine
          width={560}
          height={200}
          title="Line"
          min={0}
          max={4}
          points={[{ value: 1, label: "p" }]}
          interval={[1, 3]}
          progress={props.accessor ? animated : progress()}
        />
      </At>
      <At column={3} row={4}>
        <Matrix rows={[[1, 2], [3, 4]]} progress={props.accessor ? animated : progress()} />
      </At>
      <At column={0} row={5}>
        <FlowDiagram
          width={560}
          height={360}
          title="Flow"
          nodes={[{ id: "a", label: "A" }, { id: "b", label: "B" }]}
          edges={[{ from: "a", to: "b" }]}
          nodeWidth={120}
          nodeHeight={60}
          progress={props.accessor ? animated : progress()}
        />
      </At>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="every"
    width={2240}
    height={2160}
    fps={30}
    durationInFrames={121}
    component={Scene}
    defaultProps={{ progress: 1, accessor: false }}
  />
));
