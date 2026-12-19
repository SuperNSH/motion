import { mount } from "nsh";
import { Composition, VennDiagram } from "supermotion";

function Scene() {
  return <VennDiagram sets={[{ label: "Alpha", color: "red", items: ["a"] }, { label: "Beta", items: ["b"] }]} progress={1} />;
}

mount(() => <Composition id="bad-colour" width={960} height={640} fps={30} durationInFrames={60} component={Scene} />);
