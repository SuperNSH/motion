import { gpuView, mount } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";
import { Badge } from "motion-badge/native";

// A GPU view: the `Quad` renderer of this crate draws its box every frame.
const Quad = gpuView("motion-badge/quad", { props: [] });

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#101820", alignItems: "center", justifyContent: "center" }}>
      <Badge label="Drawn by a Rust component" />
      <Quad style={{ width: 640, height: 240, marginTop: 32, borderRadius: 16 }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="badge" width={1280} height={720} fps={30} durationInFrames={60} component={Scene} />);
