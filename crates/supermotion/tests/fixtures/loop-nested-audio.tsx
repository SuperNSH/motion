import { mount } from "nsh";
import { Audio, Composition, Loop } from "supermotion";

function Scene() {
  return (
    <Loop durationInFrames={3} times={2}>
      <Loop durationInFrames={2}>
        <Audio src="clip.wav" />
      </Loop>
    </Loop>
  );
}

mount(() => <Composition id="loop-nested-audio" width={320} height={180} fps={30} durationInFrames={6} component={Scene} />);
