import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Effects, Fx } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Effects chain={[Fx.edge({ amount: 0.8 })]} style={{ position: "absolute", left: 0, top: 0, width: 200, height: 100 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 100, height: 100, backgroundColor: "rgba(255, 255, 255, 0.04)" }} />
        <View style={{ position: "absolute", left: 100, top: 0, width: 100, height: 100, backgroundColor: "#000000" }} />
      </Effects>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="edge-alpha" width={200} height={100} fps={30} durationInFrames={4} component={Scene} />);
