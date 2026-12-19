import { mount } from "nsh";
import { AbsoluteFill, Composition, Plasma } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Plasma />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="plasma" width={128} height={72} fps={30} durationInFrames={12} component={Scene} />);
