import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Effects, Fx } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Effects chain={[Fx.anamorphicFlare({ threshold: 0.5, intensity: 2, length: 0.5 })]} style={{ position: "absolute", left: 0, top: 0, width: 200, height: 100 }}>
        <View style={{ position: "absolute", left: 95, top: 45, width: 10, height: 10, backgroundColor: "#ffffff" }} />
      </Effects>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="anamorphic" width={200} height={100} fps={30} durationInFrames={4} component={Scene} />);
