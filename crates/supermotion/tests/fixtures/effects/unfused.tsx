import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Effects, Fx } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Effects chain={[Fx.tint({ color: "#ff8800", amount: 0.7 }), Fx.blur(0), Fx.vignette({ strength: 0.5 }), Fx.blur(0), Fx.temperature(0.4), Fx.blur(0), Fx.grain({ amount: 0.1 })]}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 200, height: 200, backgroundColor: "rgba(255, 0, 0, 0.5)" }} />
        <View style={{ position: "absolute", left: 200, top: 0, width: 200, height: 200, backgroundImage: "linear-gradient(90deg, #ff4020, #2060ff)" }} />
        <View style={{ position: "absolute", left: 400, top: 0, width: 200, height: 200, backgroundColor: "rgba(40, 200, 90, 0.3)" }} />
      </Effects>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="chain" width={600} height={200} fps={30} durationInFrames={10} component={Scene} />);
