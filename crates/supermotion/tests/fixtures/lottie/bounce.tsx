import { mount } from "nsh";
import { AbsoluteFill, Composition, Lottie } from "supermotion";
import bounce from "./bounce.json";

type Props = { loop?: boolean; direction?: "forward" | "reverse" | "alternate"; recolor?: boolean };

function Scene(props: Props) {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Lottie
        data={bounce}
        loop={props.loop}
        direction={props.direction}
        colors={props.recolor === true ? { "#fa7317": "#22c55e" } : undefined}
      />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="bounce" width={640} height={360} fps={30} durationInFrames={200} component={Scene} />);
