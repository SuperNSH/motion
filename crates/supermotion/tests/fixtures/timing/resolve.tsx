import { mount, View } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

function Scene() {
  return <AbsoluteFill><View style={{ width: 10, height: 10 }} /></AbsoluteFill>;
}

mount(() => (
  <Composition
    id="resolved"
    width={320}
    height={180}
    fps={30}
    durationInFrames={10}
    defaultProps={{ seconds: 4 }}
    calculateMetadata={({ props }) => ({ durationInFrames: props.seconds * 30, width: 480 })}
    component={Scene}
  />
));
