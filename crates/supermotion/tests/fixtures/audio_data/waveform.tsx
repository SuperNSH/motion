import { mount } from "nsh";
import { AbsoluteFill, Composition, Waveform } from "supermotion";

type Props = { src: string; progress: number };

function Scene(props: Props) {
  return (
    <AbsoluteFill>
      <Waveform src={props.src} points={64} color="#ffffff" progress={() => props.progress} style={{ width: 320, height: 160 }} />
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="waveform"
    width={320}
    height={160}
    fps={30}
    durationInFrames={30}
    component={Scene}
    defaultProps={{ src: "", progress: 0 }}
  />
));
