import { mount, View } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

function Scene() {
  return <AbsoluteFill><View style={{ width: 10, height: 10 }} /></AbsoluteFill>;
}

mount(() => (
  <Composition
    id="broken"
    width={320}
    height={180}
    fps={30}
    durationInFrames={10}
    calculateMetadata={async () => {
      throw new Error("the track is missing");
    }}
    component={Scene}
  />
));
