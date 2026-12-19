import { mount } from "nsh";
import { Composition, Gantt } from "supermotion";

function Scene() {
  return <Gantt width={640} height={360} progress={1} tasks={[{ label: "Design", start: 0, end: 2, complete: 2 }]} />;
}

mount(() => <Composition id="gantt-complete" width={640} height={360} fps={30} durationInFrames={60} component={Scene} />);
