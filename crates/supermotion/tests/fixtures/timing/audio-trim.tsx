import { mount } from "nsh";
import { AbsoluteFill, Audio, Composition, Sequence } from "supermotion";

function Scene(props: { src: string }) {
  return (
    <AbsoluteFill>
      <Sequence trimBefore={15}>
        <Audio src={props.src} />
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="audio-trim"
    width={320}
    height={180}
    fps={30}
    durationInFrames={60}
    defaultProps={{ src: "tone.wav" }}
    component={Scene}
  />
));
