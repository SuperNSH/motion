import { mount, View } from "nsh";
import { AbsoluteFill, Audio, Composition, interpolate, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#101820" }}>
      <View
        style={{
          position: "absolute",
          left: interpolate(frame(), [0, 44], [0, 52]),
          top: 12,
          width: 12,
          height: 12,
          backgroundColor: "#ffcc00",
        }}
      />
      <Audio src="tone.wav" />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="sound" width={64} height={36} fps={30} durationInFrames={45} component={Scene} />);
