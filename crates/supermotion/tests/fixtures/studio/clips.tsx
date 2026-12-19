import { mount } from "nsh";
import { AbsoluteFill, Composition, Sequence, Video } from "supermotion";

function Clips() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Sequence name="Backdrop" from={0} durationInFrames={30}>
        {() => <Video src="clip.mp4" muted style={{ width: 160, height: 90 }} />}
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="clips" width={320} height={180} fps={30} durationInFrames={30} component={Clips} />
));
