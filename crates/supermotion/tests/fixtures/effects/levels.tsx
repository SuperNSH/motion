import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Effects, Fx } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Effects chain={[Fx.levels({ black: 0.5 })]} style={{ position: "absolute", left: 0, top: 0, width: 100, height: 100 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 100, height: 100, backgroundColor: "#808080" }} />
      </Effects>
      <Effects chain={[Fx.levels({ white: 0.5 })]} style={{ position: "absolute", left: 100, top: 0, width: 100, height: 100 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 100, height: 100, backgroundColor: "#404040" }} />
      </Effects>
      <Effects chain={[Fx.levels({ gamma: 2 })]} style={{ position: "absolute", left: 200, top: 0, width: 100, height: 100 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 100, height: 100, backgroundColor: "#404040" }} />
      </Effects>
      <Effects chain={[Fx.levels({ outBlack: 0.2, outWhite: 0.6 })]} style={{ position: "absolute", left: 300, top: 0, width: 100, height: 100 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 50, height: 100, backgroundColor: "#000000" }} />
        <View style={{ position: "absolute", left: 50, top: 0, width: 50, height: 100, backgroundColor: "#ffffff" }} />
      </Effects>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="levels" width={400} height={100} fps={30} durationInFrames={4} component={Scene} />);
