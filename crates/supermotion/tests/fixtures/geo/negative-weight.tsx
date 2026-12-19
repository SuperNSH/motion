import { mount } from "nsh";
import { Composition, NetworkGraph } from "supermotion";

function Scene() {
  return (
    <NetworkGraph width={640} height={360} progress={1} nodes={[{ id: "a", label: "A" }, { id: "b", label: "B" }]} edges={[{ from: "a", to: "b", weight: -3 }]} />
  );
}

mount(() => <Composition id="negative-weight" width={640} height={360} fps={30} durationInFrames={60} component={Scene} />);
