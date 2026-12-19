import { mount } from "nsh";
import { AbsoluteFill, Audio, Composition, Sequence } from "supermotion";

function Scene(props: { src: string }) {
  return (
    <AbsoluteFill>
      <Sequence playbackRate={49}>
        <Sequence playbackRate={1 / 49}>
          <Audio src={props.src} />
        </Sequence>
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="audio-rate"
    width={320}
    height={180}
    fps={30}
    durationInFrames={60}
    defaultProps={{ src: "tone.wav" }}
    component={Scene}
  />
));
