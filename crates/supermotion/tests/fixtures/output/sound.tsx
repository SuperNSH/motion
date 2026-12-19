import { mount } from "nsh";
import { AbsoluteFill, Audio, Composition } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#101820" }}>
      <Audio src="tone.wav" />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="sound" width={64} height={36} fps={30} durationInFrames={30} component={Scene} />);
