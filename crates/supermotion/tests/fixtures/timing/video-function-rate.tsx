import { mount } from "nsh";
import { AbsoluteFill, Composition, Sequence, Video } from "supermotion";

function Scene(props: { src: string }) {
  return (
    <AbsoluteFill>
      <Sequence durationInFrames={30}>
        <Video src={props.src} playbackRate={() => 1} />
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="video-function-rate"
    width={320}
    height={180}
    fps={30}
    durationInFrames={60}
    defaultProps={{ src: "clip.mp4" }}
    component={Scene}
  />
));
