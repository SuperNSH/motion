import { mount } from "nsh";
import { AbsoluteFill, Composition, Lottie } from "supermotion";
import bounce from "./bounce.json";
import burst from "./burst.json";
import precomp from "./precomp.json";
import trim from "./trim.json";

const samples = { bounce, burst, precomp, trim };

type Props = { name: "bounce" | "burst" | "precomp" | "trim" };

function Scene(props: Props) {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Lottie data={samples[props.name]} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="samples" width={640} height={360} fps={30} durationInFrames={120} component={Scene} />);
