import { mount } from "nsh";
import { AbsoluteFill, Composition, NumberWheel } from "supermotion";

type Props = { digitWidth?: number };

function Scene(props: Props) {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <NumberWheel to={100} fontSize={48} color="#ffffff" digitWidth={props.digitWidth ?? 34} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="wheel-bad" width={320} height={180} fps={30} durationInFrames={10} component={Scene} />);
