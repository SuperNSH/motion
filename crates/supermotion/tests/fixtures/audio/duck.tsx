import { mount } from "nsh";
import { Audio, Composition, duck } from "supermotion";

const speech = duck({ under: [{ from: 10, to: 20 }], to: 0.2, fade: 4 });

function Scene() {
  return <Audio src="clip.wav" volume={speech} />;
}

mount(() => <Composition id="duck" width={320} height={180} fps={30} durationInFrames={30} component={Scene} />);
