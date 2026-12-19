import { mount } from "nsh";
import { AbsoluteFill, BeatPulse, Composition } from "supermotion";

type Props = { src: string };

function Scene(props: Props) {
  return (
    <AbsoluteFill>
      <BeatPulse src={props.src} size={160} color="#ffffff" />
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="pulse" width={160} height={160} fps={30} durationInFrames={60} component={Scene} defaultProps={{ src: "" }} />
));
