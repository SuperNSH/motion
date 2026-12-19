import { mount, View } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

function Scene() {
  return <AbsoluteFill><View style={{ width: 10, height: 10 }} /></AbsoluteFill>;
}

mount(() => <Composition id="bad" width={640} height={360} fps={30} durationInFrames={10} motionBlur={{ samples: 65 }} component={Scene} />);
