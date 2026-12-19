import { mount, View } from "nsh";
import { AbsoluteFill, Composition, keyframes } from "supermotion";

function Scene() {
  const bad = keyframes([{ at: 0, value: 1 }, { at: 5, value: [1, 2] }]);
  return <AbsoluteFill><View style={{ width: bad(0) as number, height: 10 }} /></AbsoluteFill>;
}

mount(() => <Composition id="bad-keyframes" width={40} height={40} fps={30} durationInFrames={5} component={Scene} />);
