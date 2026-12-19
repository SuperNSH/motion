import { mount, Text, View } from "nsh";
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
  interpolate,
  LineChart,
  Matrix,
  NumberLine,
  ParametricPlot,
  PieChart,
  ProgressRing,
  RaceChart,
  RadarChart,
  random,
  ScatterChart,
  Sequence,
  Sparkline,
  Treemap,
  useCurrentFrame,
  VectorField,
} from "supermotion";

const SCENE = 60;
const BACKGROUND = "#05070d";
const ACCENT = "#38bdf8";

function At(props: { x: number; y: number; children?: unknown }) {
  return <View style={{ position: "absolute", left: props.x, top: props.y }}>{props.children}</View>;
}

function Scene(props: { index: number; title: string; children?: unknown }) {
  const frame = useCurrentFrame();
  const opacity = () => interpolate(frame(), [0, 8, SCENE - 10, SCENE], [0, 1, 1, 0], { extrapolateRight: "clamp" });
  return (
    <AbsoluteFill style={{ opacity: opacity() }}>
      <At x={56} y={52}>
        <Text style={{ color: ACCENT, fontSize: 22, fontWeight: 600, letterSpacing: 4 }}>
          {String(props.index).padStart(2, "0") + "  ·  " + props.title.toUpperCase()}
        </Text>
      </At>
      {props.children}
    </AbsoluteFill>
  );
}

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug"];
const CLOUD = [12, 15, 14, 19, 23, 21, 27, 31];
const EDGE = [8, 9, NaN, 13, 15, 16, NaN, 22];
const LEGACY = [14, 13, 11, 9, 8, 6, 5, 4];

function Bars() {
  return (
    <>
      <At x={56} y={130}>
        <BarChart
          width={900}
          height={880}
          title="Grouped, vertical"
          subtitle="Signups per quarter, thousands"
          categories={["Q1", "Q2", "Q3", "Q4"]}
          series={[
            { name: "2024", values: [42, 38, -6, 51] },
            { name: "2025", values: [55, 61, 58, 74] },
          ]}
          caption="Q3 2024 dipped below zero after the migration."
          valueFormat={{ compact: false, decimals: 0 }}
        />
      </At>
      <At x={984} y={130}>
        <BarChart
          width={880}
          height={880}
          title="Stacked, horizontal"
          subtitle="Revenue by region, USD millions"
          orientation="horizontal"
          layout="stacked"
          categories={["EMEA", "APAC", "Americas"]}
          series={[
            { name: "Subscriptions", values: [31, 24, 47] },
            { name: "Services", values: [9, 6, 12] },
            { name: "Refunds", values: [-2, -1, -4] },
          ]}
          valueFormat={{ prefix: "$" }}
        />
      </At>
    </>
  );
}

function Lines() {
  return (
    <>
      <At x={56} y={130}>
        <LineChart
          width={900}
          height={880}
          title="Smooth lines with a gap"
          subtitle="Weekly active devices, thousands"
          categories={MONTHS}
          series={[
            { name: "Cloud", values: CLOUD },
            { name: "Edge", values: EDGE },
            { name: "Legacy", values: LEGACY },
          ]}
          curve="smooth"
        />
      </At>
      <At x={984} y={130}>
        <AreaChart
          width={880}
          height={880}
          title="Stacked areas"
          subtitle="Traffic share by channel"
          categories={["Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]}
          stacked
          series={[
            { name: "Search", values: [30, 34, 31, 40, 44, 38] },
            { name: "Social", values: [18, 15, 22, 19, 25, 27] },
            { name: "Direct", values: [12, 14, 11, 16, 13, 20] },
          ]}
        />
      </At>
    </>
  );
}

function Parts() {
  return (
    <>
      <At x={56} y={130}>
        <PieChart
          width={560}
          height={500}
          title="Pie"
          data={[
            { label: "Desktop", value: 46 },
            { label: "Mobile", value: 31 },
            { label: "Tablet", value: 9 },
            { label: "Other", value: 14 },
          ]}
        />
      </At>
      <At x={680} y={130}>
        <PieChart
          width={560}
          height={500}
          title="Donut"
          donut
          data={[
            { label: "Paid", value: 58 },
            { label: "Trial", value: 27 },
            { label: "Free", value: 15 },
          ]}
        />
      </At>
      <At x={1304} y={130}>
        <Treemap
          width={560}
          height={500}
          title="Treemap"
          data={[
            { label: "Core", value: 40 },
            { label: "Render", value: 22 },
            { label: "Audio", value: 14 },
            { label: "Docs", value: 10 },
            { label: "Tests", value: 8 },
            { label: "Tools", value: 6 },
          ]}
        />
      </At>
      <At x={56} y={660}>
        <Funnel
          width={900}
          height={380}
          title="Funnel"
          stages={[
            { label: "Visited", value: 10000 },
            { label: "Signed up", value: 4200 },
            { label: "Activated", value: 1600 },
            { label: "Paid", value: 380 },
          ]}
        />
      </At>
      <At x={1000} y={660}>
        <Gauge
          width={420}
          height={380}
          title="Uptime"
          value={99.2}
          min={95}
          max={100}
          valueFormat={{ decimals: 1, suffix: "%" }}
          label="last 30 days"
        />
      </At>
      <At x={1460} y={700}>
        <ProgressRing size={260} value={0.72} label="72%" />
      </At>
    </>
  );
}

const SCATTER_A = Array.from(
  { length: 24 },
  (_, i) => ({ x: i * 0.5 - 6, y: Math.sin(i * 0.7) * 4 + random("a" + i) * 2 }),
);
const SCATTER_B = Array.from({ length: 16 }, (_, i) => ({ x: i * 0.6 - 4, y: 4 - i * 0.35 + random("b" + i) * 2 }));

function Distributions() {
  return (
    <>
      <At x={56} y={130}>
        <ScatterChart
          width={900}
          height={440}
          title="Scatter"
          subtitle="Two clusters, negative coordinates included"
          series={[
            { name: "Cohort A", points: SCATTER_A },
            { name: "Cohort B", points: SCATTER_B },
          ]}
        />
      </At>
      <At x={984} y={130}>
        <Heatmap
          width={880}
          height={440}
          title="Diverging heatmap"
          mode="diverging"
          rows={["Mon", "Tue", "Wed", "Thu"]}
          columns={["6a", "9a", "12p", "3p", "6p", "9p"]}
          values={[
            [-4, -2, 1, 3, 2, -1],
            [-1, 0, 2, 5, 4, 1],
            [2, 4, 6, 3, -2, -3],
            [-3, -5, -1, 1, 3, 2],
          ]}
        />
      </At>
      <At x={56} y={600}>
        <RadarChart
          width={620}
          height={460}
          title="Radar"
          axes={["Speed", "Power", "Range", "Comfort", "Price"]}
          series={[
            { name: "Model A", values: [4, 3, 5, 2, 4] },
            { name: "Model B", values: [2, 5, 3, 4, 1] },
          ]}
        />
      </At>
      <At x={720} y={600}>
        <AnimatedTable
          width={1160}
          title="Animated table"
          rowHeight={48}
          columns={[{ label: "City" }, { label: "Population", format: { compact: true } }, {
            label: "Growth",
            format: { percent: true, decimals: 1 },
          }]}
          rows={[
            ["Lisbon", 548000, 0.012],
            ["Porto", 232000, -0.004],
            ["Faro", 64000, 0.021],
          ]}
        />
      </At>
    </>
  );
}

function Race() {
  return (
    <At x={56} y={130}>
      <RaceChart
        width={1808}
        height={880}
        title="Bar race"
        subtitle="Keyframes interpolate; bars re-rank by value"
        periods={["2019", "2020", "2021", "2022"]}
        stepFrames={20}
        top={6}
        keyframes={[
          { Aurora: 120, Basil: 90, Cinder: 70, Dune: 60, Ember: 40, Fjord: 25 },
          { Aurora: 130, Basil: 124, Cinder: 72, Dune: 80, Ember: 55, Fjord: 30 },
          { Aurora: 138, Basil: 128, Cinder: 110, Dune: 96, Ember: 60, Fjord: 52 },
          { Aurora: 150, Basil: 133, Cinder: 118, Dune: 104, Ember: 92, Fjord: 61 },
        ]}
      />
    </At>
  );
}

function Functions() {
  return (
    <>
      <At x={56} y={130}>
        <FunctionPlot
          width={900}
          height={520}
          title="y = sin x"
          fn={(x: number) => Math.sin(x)}
          x={[-6.5, 6.5]}
          y={[-1.5, 1.5]}
        />
      </At>
      <At x={984} y={130}>
        <FunctionPlot
          width={880}
          height={520}
          title="y = tan x, split at the poles"
          fn={(x: number) => Math.tan(x)}
          x={[-6.5, 6.5]}
          y={[-4, 4]}
          color="#f47230"
        />
      </At>
      <At x={56} y={690}>
        <ParametricPlot
          width={620}
          height={370}
          title="Lissajous"
          fn={(t: number) => [Math.sin(3 * t), Math.sin(2 * t)]}
        />
      </At>
      <At x={720} y={690}>
        <NumberLine
          width={1160}
          height={300}
          title="Number line"
          min={-3}
          max={5}
          points={[{ value: -2, label: "a" }, { value: 1.5, label: "b", open: true }, { value: 4, label: "c" }]}
          interval={[-1, 2]}
        />
      </At>
    </>
  );
}

function Vectors() {
  return (
    <>
      <At x={56} y={130}>
        <VectorField
          width={900}
          height={520}
          title="Vector field"
          field={(x: number, y: number) => [-y, x * 0.5 + 0.4]}
        />
      </At>
      <At x={984} y={130}>
        <FlowDiagram
          width={880}
          height={520}
          nodeWidth={160}
          nodeHeight={70}
          title="Flow"
          nodes={[
            { id: "in", label: "Input" },
            { id: "parse", label: "Parse the file" },
            { id: "check", label: "Validate" },
            { id: "out", label: "Publish", color: "#00b894" },
          ]}
          edges={[
            { from: "in", to: "parse" },
            { from: "parse", to: "check", label: "ok" },
            { from: "check", to: "out" },
            { from: "check", to: "parse", label: "retry" },
          ]}
        />
      </At>
      <At x={56} y={690}>
        <Matrix rows={[[1, 0.5, -2], [0, 3, 1.25], [-1, 4, 0.1]]} cellWidth={150} cellHeight={100} />
      </At>
      <At x={1000} y={720}>
        <Sparkline values={[3, 5, 4, 7, NaN, 8, 6, 9, 12, 10]} width={820} height={140} area />
      </At>
    </>
  );
}

function Reel() {
  return (
    <AbsoluteFill style={{ backgroundColor: BACKGROUND }}>
      <Sequence from={0} durationInFrames={SCENE}>
        <Scene index={1} title="Bars">
          <Bars />
        </Scene>
      </Sequence>
      <Sequence from={SCENE} durationInFrames={SCENE}>
        <Scene index={2} title="Lines and areas">
          <Lines />
        </Scene>
      </Sequence>
      <Sequence from={SCENE * 2} durationInFrames={SCENE}>
        <Scene index={3} title="Parts of a whole">
          <Parts />
        </Scene>
      </Sequence>
      <Sequence from={SCENE * 3} durationInFrames={SCENE}>
        <Scene index={4} title="Distributions">
          <Distributions />
        </Scene>
      </Sequence>
      <Sequence from={SCENE * 4} durationInFrames={SCENE}>
        <Scene index={5} title="Race">
          <Race />
        </Scene>
      </Sequence>
      <Sequence from={SCENE * 5} durationInFrames={SCENE}>
        <Scene index={6} title="Functions">
          <Functions />
        </Scene>
      </Sequence>
      <Sequence from={SCENE * 6} durationInFrames={SCENE}>
        <Scene index={7} title="Vectors, matrices and flow">
          <Vectors />
        </Scene>
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="charts"
    width={1920}
    height={1080}
    fps={30}
    durationInFrames={SCENE * 7}
    background={BACKGROUND}
    component={Reel}
  />
));
