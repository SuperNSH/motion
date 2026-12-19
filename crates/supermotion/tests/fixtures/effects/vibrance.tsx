import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Effects, Fx } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Effects chain={[Fx.vibrance({ amount: 1 })]} style={{ position: "absolute", left: 0, top: 0, width: 100, height: 100 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 100, height: 100, backgroundColor: "#808080" }} />
      </Effects>
      <Effects chain={[Fx.vibrance({ amount: 1 })]} style={{ position: "absolute", left: 100, top: 0, width: 100, height: 100 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 100, height: 100, backgroundColor: "#806060" }} />
      </Effects>
      <Effects chain={[Fx.vibrance({ amount: 1 })]} style={{ position: "absolute", left: 200, top: 0, width: 100, height: 100 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 100, height: 100, backgroundColor: "#ff0000" }} />
      </Effects>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="vibrance" width={300} height={100} fps={30} durationInFrames={4} component={Scene} />);
