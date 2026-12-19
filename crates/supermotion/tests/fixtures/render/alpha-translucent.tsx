import { mount } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

// An empty scene over a translucent white background: the painter clears to (255, 255, 255, 128).
function Scene() {
  return <AbsoluteFill />;
}

mount(() => <Composition id="translucent" width={320} height={180} fps={30} durationInFrames={4} background="rgba(255, 255, 255, 0.5)" component={Scene} />);
