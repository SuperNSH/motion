import { mount } from "nsh";
import { AbsoluteFill, Composition, Lottie } from "supermotion";
import animation from "./native_features.json";

type Props = { recolor?: boolean };

function Scene(props: Props) {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Lottie
        data={animation}
        colors={props.recolor === true ? { "#fa7317": "#22c55e" } : undefined}
      />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="native_features" width={320} height={200} fps={30} durationInFrames={60} component={Scene} />);
