import { mount } from "nsh";
import { AbsoluteFill, Composition, Lottie } from "supermotion";
import animation from "./native_merge_modes.json";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Lottie data={animation} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="native_merge_modes" width={300} height={100} fps={30} durationInFrames={30} component={Scene} />);
