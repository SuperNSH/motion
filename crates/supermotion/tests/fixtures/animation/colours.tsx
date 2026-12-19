import { mount, View } from "nsh";
import { AbsoluteFill, blendColors, Composition } from "supermotion";

const COLOURS = [
  blendColors("#0000ff", "#ffff00", 0.5),
  blendColors("#0000ff", "#ffff00", 0.5, "oklab"),
  blendColors("transparent", "#ff0000", 0.5, "oklab"),
  blendColors("#ff0000", "#0000ff", 0.5, "oklch"),
];

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      {COLOURS.map((colour, index) => (
        <View style={{ position: "absolute", left: 100 * index, top: 0, width: 100, height: 100, backgroundColor: colour }} />
      ))}
    </AbsoluteFill>
  );
}

mount(() => <Composition id="colours" width={400} height={100} fps={30} durationInFrames={1} component={Scene} />);
