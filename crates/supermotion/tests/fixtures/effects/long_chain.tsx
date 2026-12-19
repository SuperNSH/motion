import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Effects, Fx } from "supermotion";

const identity = Array.from({ length: 200 }, () => Fx.tint({ amount: 0 }));

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Effects chain={[...identity, Fx.tint({ color: "#0000ff", amount: 1 })]} style={{ position: "absolute", left: 0, top: 0, width: 96, height: 48 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 96, height: 48, backgroundColor: "#ff0000" }} />
      </Effects>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="long_chain" width={96} height={48} fps={30} durationInFrames={2} component={Scene} />);
