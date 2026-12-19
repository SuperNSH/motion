import { mount } from "nsh";
import { AbsoluteFill, Audio, Composition, crossfade } from "supermotion";

const swap = crossfade({ at: 10, duration: 20 });

function Scene() {
  return (
    <AbsoluteFill>
      <Audio src="a.wav" volume={swap.fadeOut} />
      <Audio src="b.wav" volume={swap.fadeIn} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="crossfade" width={320} height={180} fps={30} durationInFrames={40} component={Scene} />);
