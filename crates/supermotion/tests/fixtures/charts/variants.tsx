import { mount } from "nsh";
import { BarChart, Composition, FlowDiagram, Gauge, PieChart, RaceChart, RadarChart, Treemap, useCurrentFrame } from "supermotion";

type Props = { kind: string };

function Scene(props: Props) {
  const frame = useCurrentFrame();
  if (props.kind === "live-gauge") return <Gauge width={480} height={340} value={frame() * 1.5} progress={1} />;
  if (props.kind === "small-pie") {
    return <PieChart width={300} height={200} title="Share" data={[{ label: "a", value: 1 }, { label: "b", value: 2 }]} />;
  }
  if (props.kind === "bad-color") {
    return <BarChart width={400} height={300} categories={["a"]} series={[{ name: "s", values: [1], color: "notacolor" }]} />;
  }
  if (props.kind === "pie-nine") {
    return <PieChart width={620} height={380} data={Array.from({ length: 9 }, (_, index) => ({ label: "s" + index, value: index + 1 }))} />;
  }
  if (props.kind === "pie-three") {
    return <PieChart width={560} height={300} title="Pie" data={[{ label: "Alpha", value: 20 }, { label: "Beta", value: 30 }, { label: "Gamma", value: 50 }]} />;
  }
  if (props.kind === "treemap-nine") {
    return <Treemap width={600} height={400} data={Array.from({ length: 9 }, (_, index) => ({ label: "i" + index, value: index + 1 }))} />;
  }
  if (props.kind === "flow-wide") {
    return (
      <FlowDiagram
        width={900}
        height={500}
        nodes={[{ id: "a", label: "A" }, { id: "b", label: "B" }, { id: "c", label: "C" }, { id: "d", label: "D" }, { id: "e", label: "E" }]}
        edges={[{ from: "a", to: "b" }, { from: "b", to: "c" }, { from: "c", to: "d" }, { from: "d", to: "e" }]}
      />
    );
  }
  if (props.kind === "race-forty") {
    const frames = [0, 1].map((k) => {
      const frame: Record<string, number> = {};
      for (let i = 0; i < 40; i++) frame["e" + i] = ((i * 37 + k * 53) % 97) + 1;
      return frame;
    });
    return <RaceChart width={1280} height={720} top={8} keyframes={frames} />;
  }
  if (props.kind === "categories-text") {
    return <BarChart width={400} height={300} categories={"abc" as unknown as string[]} series={[{ name: "s", values: [1] }]} />;
  }
  if (props.kind === "domain") {
    return <BarChart width={400} height={300} categories={["a"]} series={[{ name: "s", values: [5] }]} domain={[0, 1]} />;
  }
  return <RadarChart width={400} height={300} axes={["a", "b", "c"]} series={[{ name: "s", values: [1, -2, 3] }]} />;
}

mount(() => (
  <Composition id="variants" width={480} height={360} fps={30} durationInFrames={120} component={Scene} defaultProps={{ kind: "live-gauge" }} />
));
