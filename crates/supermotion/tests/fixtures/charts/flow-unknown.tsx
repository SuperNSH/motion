import { mount } from "nsh";
import { Composition, FlowDiagram } from "supermotion";

function Scene() {
  return <FlowDiagram width={600} height={300} nodes={[{ id: "a", label: "A" }]} edges={[{ from: "a", to: "zz" }]} />;
}

mount(() => <Composition id="flow" width={600} height={300} fps={30} durationInFrames={2} component={Scene} />);
