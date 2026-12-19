import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, Img } from "supermotion";
import orb from "./orb.png";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#101820" }}>
      <Img src={orb} style={{ width: 64, height: 64 }} />
      <Text style={{ color: "#ffffff" }}>preview scene</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="main" width={640} height={360} fps={30} durationInFrames={10} component={Scene} />);
