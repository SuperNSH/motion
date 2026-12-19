import { mount } from "nsh";
import { Audio, Composition, type AudioProps } from "supermotion";

function Scene(props: AudioProps) {
  return <Audio {...props} />;
}

mount(() => (
  <Composition
    id="audio-props"
    width={320}
    height={180}
    fps={30}
    durationInFrames={30}
    defaultProps={{ src: "clip.wav" }}
    component={Scene}
  />
));
