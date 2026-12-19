import { mount } from "nsh";
import { Audio, Composition } from "supermotion";

function Scene() {
  return <Audio src="clip.wav" fadeIn={6} fadeOut={6} />;
}

mount(() => <Composition id="fade" width={320} height={180} fps={30} durationInFrames={30} component={Scene} />);
