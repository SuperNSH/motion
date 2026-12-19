import { mount } from "nsh";
import { AbsoluteFill, Composition, Path, Svg, useCurrentFrame } from "supermotion";

type Props = { kind: string; draw: number };

const RED = "#ff0000";
const BLUE = "#0000ff";

function Scene(props: Props) {
  const frame = useCurrentFrame();
  if (props.kind === "zero") {
    return (
      <AbsoluteFill>
        <Path d="M 60 50 L 260 50" stroke={RED} strokeWidth={30} cap="round" draw={props.draw} />
      </AbsoluteFill>
    );
  }
  if (props.kind === "half") {
    return (
      <AbsoluteFill>
        <Path d="M 20 50 L 300 50" stroke={RED} strokeWidth={10} cap="butt" draw={props.draw} />
      </AbsoluteFill>
    );
  }
  if (props.kind === "padded") {
    return (
      <AbsoluteFill>
        <Path d="M 100 50 L 200 50" stroke={RED} strokeWidth={40} cap="round" />
      </AbsoluteFill>
    );
  }
  if (props.kind === "number") {
    return (
      <AbsoluteFill>
        <Path d="M 20 50 L 300 50" stroke={RED} strokeWidth={10} cap="butt" draw={props.draw} />
      </AbsoluteFill>
    );
  }
  if (props.kind === "accessor") {
    return (
      <AbsoluteFill>
        <Path d="M 20 50 L 300 50" stroke={RED} strokeWidth={10} cap="butt" draw={() => frame() / 100} />
      </AbsoluteFill>
    );
  }
  if (props.kind === "filled") {
    return (
      <AbsoluteFill>
        <Path d="M 80 30 H 240 V 70 H 80 Z" stroke={RED} strokeWidth={20} fill={BLUE} join="miter" />
      </AbsoluteFill>
    );
  }
  if (props.kind === "fillOnly") {
    return (
      <AbsoluteFill>
        <Svg
          src={'<svg viewBox="0 0 10 10"><rect x="2" y="2" width="6" height="6" fill="' + RED + '"/></svg>'}
          width={80}
          height={80}
          draw={props.draw}
          style={{ position: "absolute", left: 120, top: 10 }}
        />
      </AbsoluteFill>
    );
  }
  if (props.kind === "linecap") {
    return (
      <AbsoluteFill>
        <Svg
          src={'<svg viewBox="0 0 10 10"><path d="M 1 5 L 9 5" fill="none" stroke="#00ff00" stroke-width="2" stroke-linecap="round"/></svg>'}
          width={80}
          height={80}
          draw={props.draw}
          style={{ position: "absolute", left: 120, top: 10 }}
        />
      </AbsoluteFill>
    );
  }
  if (props.kind === "unsupported") {
    return (
      <AbsoluteFill>
        <Svg
          src={'<svg viewBox="0 0 10 10" fill-rule="evenodd"><rect width="10" height="10" fill="' + RED + '"/></svg>'}
          width={80}
          height={80}
          draw={props.draw}
        />
      </AbsoluteFill>
    );
  }
  return (
    <AbsoluteFill>
      <Svg
        src={'<svg viewBox="0 0 10 10"><rect width="10" height="10" fill="' + RED + '" stroke="#00ff00" stroke-width="0.5"/></svg>'}
        width={80}
        height={80}
        draw={props.draw}
        style={{ position: "absolute", left: 120, top: 10 }}
      />
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="paint"
    width={320}
    height={100}
    fps={30}
    durationInFrames={100}
    background="transparent"
    defaultProps={{ kind: "padded", draw: 1 }}
    component={Scene}
  />
));
