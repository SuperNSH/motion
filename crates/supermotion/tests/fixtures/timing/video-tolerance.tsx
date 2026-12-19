import { mount } from "nsh";
import { AbsoluteFill, Composition, Sequence, Video } from "supermotion";

function Scene(props: { src: string }) {
  return (
    <AbsoluteFill>
      <Sequence playbackRate={49}>
        <Sequence playbackRate={1 / 49}>
          <Video src={props.src} />
        </Sequence>
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="video-tolerance"
    width={320}
    height={180}
    fps={30}
    durationInFrames={60}
    defaultProps={{ src: "clip.mp4" }}
    component={Scene}
  />
));
