import { mount, View } from "nsh";
import { AbsoluteFill, Composition, interpolateColors } from "supermotion";

const STOPS = ["#ff0000", "#ffffff", "#0000ff"];

const COLOURS = [
  interpolateColors(1.5, [0, 1, 2], STOPS, { space: "oklch" }),
  interpolateColors(1.5, [0, 1, 2], STOPS, { space: "hsl" }),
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

mount(() => <Composition id="colour-stops" width={200} height={100} fps={30} durationInFrames={1} component={Scene} />);
