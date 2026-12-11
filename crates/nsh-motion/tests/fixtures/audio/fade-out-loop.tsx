import { mount } from "nsh";
import { Audio, Composition } from "nsh-motion";

function Scene() {
  return <Audio src="clip.wav" loop trimEnd={0.5} fadeOut={10} />;
}

mount(() => <Composition id="fade-out-loop" width={320} height={180} fps={30} durationInFrames={90} component={Scene} />);
