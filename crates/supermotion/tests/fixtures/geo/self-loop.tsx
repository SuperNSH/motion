import { mount } from "nsh";
import { Composition, FlowChart } from "supermotion";

function Scene() {
  return <FlowChart width={640} height={360} progress={1} nodes={[{ id: "a", label: "Retry" }]} edges={[{ from: "a", to: "a" }]} />;
}

mount(() => <Composition id="self-loop" width={640} height={360} fps={30} durationInFrames={60} component={Scene} />);
