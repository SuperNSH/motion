import { mount } from "nsh";
import { AbsoluteFill, Composition, VolumeMeter } from "supermotion";

type Props = { src: string };

function Scene(props: Props) {
  return (
    <AbsoluteFill>
      <VolumeMeter src={props.src} color="#ffffff" style={{ width: 48, height: 360 }} />
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="meter" width={48} height={360} fps={30} durationInFrames={60} component={Scene} defaultProps={{ src: "" }} />
));
