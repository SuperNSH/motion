import { mount, Text } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#101820" }}>
      <Text style={{ color: "#ffffff" }}>preview scene</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="main" width={640} height={360} fps={30} durationInFrames={10} component={Scene} />);
