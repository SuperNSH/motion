import { mount } from "nsh";
import { Audio, Composition, Loop } from "supermotion";

function Scene() {
  return (
    <Loop durationInFrames={1} times={5000}>
      <Audio src="clip.wav" />
    </Loop>
  );
}

mount(() => <Composition id="loop-many-passes" width={320} height={180} fps={30} durationInFrames={100} component={Scene} />);
