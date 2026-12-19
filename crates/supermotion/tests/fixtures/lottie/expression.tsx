import { mount } from "nsh";
import { AbsoluteFill, Composition, Lottie } from "supermotion";
import sample from "./expression.json";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Lottie data={sample} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="expression" width={640} height={360} fps={30} durationInFrames={30} component={Scene} />);
