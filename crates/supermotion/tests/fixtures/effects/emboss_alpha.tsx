import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Effects, Fx } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Effects chain={[Fx.emboss({ strength: 1, angle: 180 })]} style={{ position: "absolute", left: 0, top: 0, width: 200, height: 100 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 100, height: 100, backgroundColor: "rgba(255, 255, 255, 0.04)" }} />
        <View style={{ position: "absolute", left: 100, top: 0, width: 100, height: 100, backgroundColor: "#000000" }} />
      </Effects>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="emboss-alpha" width={200} height={100} fps={30} durationInFrames={4} component={Scene} />);
