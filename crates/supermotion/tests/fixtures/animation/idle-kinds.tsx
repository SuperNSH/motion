import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Idle } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Idle kind="float" style={{ position: "absolute", left: 20, top: 20, width: 40, height: 40 }}>
        <View style={{ width: 40, height: 40, backgroundColor: "#ffffff" }} />
      </Idle>
      <Idle kind="pulse" style={{ position: "absolute", left: 120, top: 20, width: 40, height: 40 }}>
        <View style={{ width: 40, height: 40, backgroundColor: "#ffffff" }} />
      </Idle>
      <Idle kind="shake" style={{ position: "absolute", left: 200, top: 20, width: 40, height: 40 }}>
        <View style={{ width: 40, height: 40, backgroundColor: "#ffffff" }} />
      </Idle>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="idle-kinds" width={260} height={80} fps={30} durationInFrames={30} component={Scene} />);
