import { mount, View } from "nsh";
import { AbsoluteFill, blendColors, Composition } from "supermotion";

const COLOURS = [
  blendColors("#ffffff", "#0000ff", 0.5, "oklch"),
  blendColors("#ffffff", "#0000ff", 0.5, "hsl"),
  blendColors("#808080", "#00ff00", 0.5, "hsl"),
  blendColors("#000000", "#ff0000", 0.25, "oklch"),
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

mount(() => <Composition id="colour-hue" width={400} height={100} fps={30} durationInFrames={1} component={Scene} />);
