import { mount } from "nsh";
import { Composition, VennDiagram } from "supermotion";

function Scene() {
  return (
    <VennDiagram
      width={960}
      height={640}
      theme={{ ink: "#ff0000" }}
      sets={[
        { label: "A", color: "#00ff00", items: [] },
        { label: "B", color: "#00ff00", items: ["bc"] },
        { label: "C", color: "#00ff00", items: ["bc"] },
      ]}
      progress={1}
    />
  );
}

mount(() => <Composition id="venn" width={960} height={640} fps={30} durationInFrames={60} component={Scene} />);
