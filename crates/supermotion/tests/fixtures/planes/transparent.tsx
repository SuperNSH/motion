import { mount, View } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill>
      <View style={{ position: "absolute", left: 40, top: 40, width: 80, height: 80, backgroundColor: "rgba(255, 0, 0, 0.5)" }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="transparent" width={320} height={180} fps={30} durationInFrames={4} background="transparent" component={Scene} />);
