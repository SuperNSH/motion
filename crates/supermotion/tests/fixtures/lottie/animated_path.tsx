import { mount } from "nsh";
import { AbsoluteFill, Composition, Lottie } from "supermotion";
import animation from "./animated_path.json";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Lottie data={animation} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="animated_path" width={640} height={360} fps={30} durationInFrames={60} component={Scene} />);
