import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Effects, Fx } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Effects chain={[Fx.wave({ amplitude: 10 })]} style={{ position: "absolute", left: 0, top: 0, width: 96, height: 96 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 96, height: 96, backgroundColor: "#ff0000" }} />
      </Effects>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="edge" width={96} height={96} fps={30} durationInFrames={2} component={Scene} />);
