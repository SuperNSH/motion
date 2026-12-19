import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Effects, Fx } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Effects chain={[Fx.bloom({ intensity: 3, threshold: 0.3, radius: 24 })]} style={{ position: "absolute", left: 0, top: 0, width: 200, height: 200 }}>
        <View style={{ position: "absolute", left: 80, top: 80, width: 40, height: 40, backgroundColor: "#ffffff" }} />
      </Effects>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="bloom-halo" width={200} height={200} fps={30} durationInFrames={4} component={Scene} />);
