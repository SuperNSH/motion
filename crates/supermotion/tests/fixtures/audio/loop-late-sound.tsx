import { mount } from "nsh";
import { Audio, Composition, Loop } from "supermotion";

function Scene() {
  return (
    <Loop durationInFrames={30}>
      <Audio src="clip.wav" from={35} />
    </Loop>
  );
}

mount(() => <Composition id="loop-late-sound" width={320} height={180} fps={30} durationInFrames={90} component={Scene} />);
