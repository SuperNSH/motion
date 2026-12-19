import { mount } from "nsh";
import { Audio, Composition } from "supermotion";

type Props = { mode: string; loop: boolean };

function volumeOf(mode: string): (frame: number) => number {
  if (mode === "fade") return (frame) => frame / 999;
  if (mode === "constant") return () => 0.5;
  if (mode === "sine") return (frame) => 0.5 + 0.5 * Math.sin(frame / 30);
  if (mode === "wild") return (frame) => Math.abs(Math.sin(frame * 12.9898) * 43758.5453) % 1;
  return (frame) => (frame === 3 ? 4.5 : 0.5);
}

function Scene(props: Props) {
  return <Audio src="clip.wav" volume={volumeOf(props.mode)} loop={props.loop} />;
}

mount(() => (
  <Composition
    id="audio-volume"
    width={320}
    height={180}
    fps={30}
    durationInFrames={1000}
    defaultProps={{ mode: "fade", loop: false }}
    component={Scene}
  />
));
