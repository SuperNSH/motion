import { mount } from "nsh";
import { Audio, Composition, Loop } from "supermotion";

function Scene() {
  return (
    <Loop durationInFrames={1}>
      <Audio src="clip.wav" />
    </Loop>
  );
}

mount(() => <Composition id="loop-cap" width={320} height={180} fps={30} durationInFrames={2000} component={Scene} />);
