import { mount } from "nsh";
import { Audio, Composition, Loop } from "supermotion";

function Scene() {
  return (
    <Loop durationInFrames={10}>
      <Audio src="clip.wav" />
    </Loop>
  );
}

mount(() => <Composition id="loop-open" width={320} height={180} fps={30} durationInFrames={30} component={Scene} />);
