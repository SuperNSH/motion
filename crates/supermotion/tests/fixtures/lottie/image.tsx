import { mount } from "nsh";
import { AbsoluteFill, Composition, Lottie } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Lottie src="image.json" />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="image" width={640} height={360} fps={30} durationInFrames={60} component={Scene} />);
