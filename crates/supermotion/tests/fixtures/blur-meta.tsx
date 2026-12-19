import { mount, View } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

function Scene() {
  return <AbsoluteFill><View style={{ width: 10, height: 10 }} /></AbsoluteFill>;
}

mount(() => [
  <Composition
    id="blurred"
    width={640}
    height={360}
    fps={30}
    durationInFrames={10}
    background="transparent"
    motionBlur={{ samples: 8, shutterAngle: 180 }}
    component={Scene}
  />,
  <Composition id="plain" width={640} height={360} fps={30} durationInFrames={10} component={Scene} />,
]);
