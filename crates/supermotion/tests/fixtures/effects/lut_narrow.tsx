import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Effects, Fx } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Effects chain={[Fx.lut({ cube: "DOMAIN_MIN 0 0 0\nDOMAIN_MAX 0.0000004 0.0000004 0.0000004\nLUT_1D_SIZE 2\n0 0 0\n1 1 1\n" })]} style={{ position: "absolute", left: 0, top: 0, width: 100, height: 100 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 100, height: 100, backgroundColor: "#ff0000" }} />
      </Effects>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="lut-narrow" width={100} height={100} fps={30} durationInFrames={4} component={Scene} />);
