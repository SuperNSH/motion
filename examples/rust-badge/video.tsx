import { mount } from "nsh";
import { AbsoluteFill, Composition } from "nsh-motion";
import { Badge } from "motion-badge/native";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#101820", alignItems: "center", justifyContent: "center" }}>
      <Badge label="Drawn by a Rust component" />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="badge" width={1280} height={720} fps={30} durationInFrames={60} component={Scene} />);
