import { mount } from "nsh";
import { AbsoluteFill, Audio, Composition, Loop } from "nsh-motion";

function Scene() {
  return (
    <AbsoluteFill>
      <Loop durationInFrames={3}>
        <Audio src="clip.wav" />
      </Loop>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="loop-audio" width={320} height={180} fps={30} durationInFrames={6} component={Scene} />);
