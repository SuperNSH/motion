import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Idle } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Idle kind="spin" period={4} style={{ position: "absolute", left: 0, top: 0, width: 200, height: 200 }}>
        <View style={{ position: "absolute", left: 40, top: 90, width: 120, height: 20, backgroundColor: "#ffffff" }} />
      </Idle>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="idle" width={200} height={200} fps={30} durationInFrames={10} component={Scene} />);
