import { mount } from "nsh";
import { Composition, FlowChart } from "supermotion";

function Scene() {
  return (
    <FlowChart
      direction="LR"
      width={1280}
      height={720}
      progress={1}
      nodes={[
        { id: "a", label: "Ingest raw events from many sources" },
        { id: "b", label: "Parse" },
        { id: "c", label: "Enrich" },
        { id: "d", label: "Store" },
        { id: "e", label: "Alert" },
      ]}
      edges={[
        { from: "a", to: "b" },
        { from: "b", to: "c" },
        { from: "c", to: "d" },
        { from: "d", to: "a", label: "loop back" },
        { from: "c", to: "e" },
        { from: "a", to: "e" },
      ]}
    />
  );
}

mount(() => <Composition id="flow-back" width={1280} height={720} fps={30} durationInFrames={60} component={Scene} />);
