import { mount, View } from "nsh";
import { AbsoluteFill, Animate, Composition, Easing, Sequence } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Sequence from={0} durationInFrames={20}>
        <Animate out="fade" outFrames={10} easing={Easing.linear}>
          <View style={{ width: 100, height: 100, backgroundColor: "#ffffff" }} />
        </Animate>
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="exit" width={120} height={120} fps={30} durationInFrames={30} component={Scene} />);
