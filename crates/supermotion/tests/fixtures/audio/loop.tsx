import { mount } from "nsh";
import { Audio, Composition, Loop } from "supermotion";

function Scene() {
  return (
    <Loop durationInFrames={10} times={3}>
      <Audio src="clip.wav" from={2} volume={0.5} />
    </Loop>
  );
}

mount(() => <Composition id="loop" width={320} height={180} fps={30} durationInFrames={30} component={Scene} />);
