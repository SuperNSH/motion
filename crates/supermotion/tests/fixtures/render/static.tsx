import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <View style={{ position: "absolute", left: 0, top: 0, width: 160, height: 180, backgroundColor: "#ff0000" }} />
      <View style={{ position: "absolute", left: 160, top: 0, width: 160, height: 90, backgroundColor: "#00ff00" }} />
      <View style={{ position: "absolute", left: 160, top: 90, width: 160, height: 90, backgroundColor: "#0000ff" }} />
      <Text style={{ position: "absolute", left: 16, top: 16, fontSize: 20, color: "#ffffff" }}>motion</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="static" width={320} height={180} fps={30} durationInFrames={20} component={Scene} />);