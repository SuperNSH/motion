import { mount } from "nsh";
import { Composition, FlowChart } from "supermotion";

type Props = { progress: number };

function Scene(props: Props) {
  return (
    <FlowChart
      width={640}
      height={360}
      nodes={[{ id: "a", label: "Ingest", color: "#ff0000" }, { id: "b", label: "Store", color: "#ff0000" }]}
      edges={[{ from: "a", to: "b", label: "raw" }]}
      progress={props.progress}
    />
  );
}

mount(() => (
  <Composition id="flow" width={640} height={360} fps={30} durationInFrames={60} component={Scene} defaultProps={{ progress: 0 }} />
));
