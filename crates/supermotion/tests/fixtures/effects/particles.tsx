import { mount } from "nsh";
import { AbsoluteFill, Composition, Confetti } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Confetti count={40} seed={3} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="particles" width={200} height={200} fps={30} durationInFrames={60} component={Scene} />);
