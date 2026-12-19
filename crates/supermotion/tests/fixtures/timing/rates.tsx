import { mount, View } from "nsh";
import { AbsoluteFill, Composition, seconds } from "supermotion";

function Bar() {
  return (
    <AbsoluteFill>
      <View style={{ position: "absolute", left: 0, top: 0, width: seconds(1), height: 40, backgroundColor: "#ff0000" }} />
    </AbsoluteFill>
  );
}

mount(() => (
  <>
    <Composition id="slow" width={320} height={180} fps={30} durationInFrames={seconds(2, 30)} component={Bar} />
    <Composition id="fast" width={320} height={180} fps={60} durationInFrames={seconds(2, 60)} component={Bar} />
  </>
));
