import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Effects, Fx } from "supermotion";

const INVERT = `TITLE "invert"
# a comment line
DOMAIN_MIN 0 0 0
DOMAIN_MAX 1 1 1
LUT_3D_SIZE 2
1 1 1
0 1 1
1 0 1
0 0 1
1 1 0
0 1 0
1 0 0
0 0 0
`;

const NO_BLUE = "LUT_1D_SIZE 2\n0 0 0\n1 1 0\n";

function inverted(size: number): string {
  const rows = [`LUT_3D_SIZE ${size}`];
  for (let b = 0; b < size; b++) {
    for (let g = 0; g < size; g++) {
      for (let r = 0; r < size; r++) rows.push(`${1 - r / (size - 1)} ${1 - g / (size - 1)} ${1 - b / (size - 1)}`);
    }
  }
  return rows.join("\n");
}

const INVERTED = inverted(33);

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Effects chain={[Fx.lut({ cube: INVERT })]} style={{ position: "absolute", left: 0, top: 0, width: 100, height: 100 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 100, height: 100, backgroundColor: "#ff0000" }} />
      </Effects>
      <Effects chain={[Fx.lut({ cube: INVERT, intensity: 0.5 })]} style={{ position: "absolute", left: 100, top: 0, width: 100, height: 100 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 100, height: 100, backgroundColor: "#ffffff" }} />
      </Effects>
      <Effects chain={[Fx.lut({ cube: NO_BLUE })]} style={{ position: "absolute", left: 200, top: 0, width: 100, height: 100 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 100, height: 100, backgroundColor: "#ffffff" }} />
      </Effects>
      <Effects chain={[Fx.lut({ cube: INVERTED })]} style={{ position: "absolute", left: 300, top: 0, width: 100, height: 100 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 100, height: 100, backgroundImage: "linear-gradient(90deg, #ff4020, #2060ff)" }} />
      </Effects>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="lut" width={400} height={100} fps={30} durationInFrames={4} component={Scene} />);
