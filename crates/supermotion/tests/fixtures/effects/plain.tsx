import { mount, View } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <View style={{ position: "absolute", left: 0, top: 0, width: 96, height: 48, backgroundImage: "linear-gradient(90deg, #ff4020, #2060ff)" }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="plain" width={96} height={48} fps={30} durationInFrames={10} component={Scene} />);
