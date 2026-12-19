import { mount } from "nsh";
import { Composition, Gantt } from "supermotion";

function Scene() {
  return <Gantt width={960} height={300} tasks={[{ label: "Build", start: 0, end: 10, color: "#ff0000" }]} progress={1} />;
}

mount(() => <Composition id="gantt" width={960} height={300} fps={30} durationInFrames={60} component={Scene} />);
