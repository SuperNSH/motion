import { mount, View } from "nsh";
import { AbsoluteFill, Composition, delayRender } from "supermotion";

function Scene() {
  delayRender("never released");
  return <AbsoluteFill><View style={{ width: 10, height: 10 }} /></AbsoluteFill>;
}

mount(() => <Composition id="hold" width={320} height={180} fps={30} durationInFrames={3} component={Scene} />);
