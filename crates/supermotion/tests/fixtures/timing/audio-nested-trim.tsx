import { mount } from "nsh";
import { AbsoluteFill, Audio, Composition, Sequence } from "supermotion";

function Scene(props: { src: string }) {
  return (
    <AbsoluteFill>
      <Sequence trimBefore={30}>
        <Sequence>
          <Audio src={props.src} />
        </Sequence>
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="audio-nested-trim"
    width={320}
    height={180}
    fps={30}
    durationInFrames={60}
    defaultProps={{ src: "tone.wav" }}
    component={Scene}
  />
));
