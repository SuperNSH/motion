import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Ease } from "supermotion";

const VALUES = [Ease.quart(0.5), Ease.bounce(0.5), Ease.steps(4)(0.6), Ease.elastic(1)(0.75), Ease.expo(0.5), Ease.back()(0.5)];

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      {VALUES.map((value, row) => (
        <View style={{ position: "absolute", left: 50 + 400 * value, top: row * 20 + 4, width: 4, height: 12, backgroundColor: "#ffffff" }} />
      ))}
    </AbsoluteFill>
  );
}

mount(() => <Composition id="easing" width={520} height={140} fps={30} durationInFrames={1} component={Scene} />);
