import { mount } from "nsh";
import { Audio, Composition, Loop, Sequence } from "supermotion";

function Scene() {
  return (
    <Loop durationInFrames={30} times={3}>
      <Sequence from={10} durationInFrames={8}>
        <Audio src="clip.wav" />
      </Sequence>
    </Loop>
  );
}

mount(() => <Composition id="loop-sequence-duration" width={320} height={180} fps={30} durationInFrames={90} component={Scene} />);
