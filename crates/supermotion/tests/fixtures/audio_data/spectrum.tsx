import { mount } from "nsh";
import { AbsoluteFill, Composition, Spectrum } from "supermotion";

type Props = { src: string; kind: "bars" | "line" | "circle" | "mirror" };

function Scene(props: Props) {
  return (
    <AbsoluteFill>
      <Spectrum src={props.src} kind={props.kind} bands={32} color="#ffffff" style={{ width: 320, height: 160 }} />
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="spectrum"
    width={320}
    height={160}
    fps={30}
    durationInFrames={30}
    component={Scene}
    defaultProps={{ src: "", kind: "bars" }}
  />
));
