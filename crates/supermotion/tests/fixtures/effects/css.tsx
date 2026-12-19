import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Effects, Fx } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Effects chain={[Fx.brightness(0.5), Fx.invert()]}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 48, height: 48, backgroundColor: "#ff0000" }} />
      </Effects>
      <Effects chain={[]}>
        <View style={{ position: "absolute", left: 48, top: 0, width: 48, height: 48, backgroundColor: "#00ff00" }} />
      </Effects>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="css" width={96} height={48} fps={30} durationInFrames={10} component={Scene} />);
