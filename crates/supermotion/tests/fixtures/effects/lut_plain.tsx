import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Effects, Fx } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Effects chain={[]} style={{ position: "absolute", left: 300, top: 0, width: 100, height: 100 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 100, height: 100, backgroundImage: "linear-gradient(90deg, #ff4020, #2060ff)" }} />
      </Effects>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="lut-plain" width={400} height={100} fps={30} durationInFrames={4} component={Scene} />);
