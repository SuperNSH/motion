import { mount } from "nsh";
import { AbsoluteFill, Audio, Composition, Sequence } from "supermotion";

function Scene(props: { src: string }) {
  return (
    <AbsoluteFill>
      <Sequence playbackRate={1.5}>
        <Audio src={props.src} playbackRate={80} />
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="audio-too-fast"
    width={320}
    height={180}
    fps={30}
    durationInFrames={60}
    defaultProps={{ src: "tone.wav" }}
    component={Scene}
  />
));
