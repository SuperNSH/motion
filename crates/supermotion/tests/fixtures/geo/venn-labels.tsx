import { mount } from "nsh";
import { Composition, VennDiagram } from "supermotion";

function Scene() {
  return (
    <VennDiagram
      width={960}
      height={640}
      progress={1}
      sets={[
        { label: "Frontend developers", items: ["ann", "bo"] },
        { label: "Backend developers", items: ["cy", "bo"] },
      ]}
    />
  );
}

mount(() => <Composition id="venn-labels" width={960} height={640} fps={30} durationInFrames={60} component={Scene} />);
