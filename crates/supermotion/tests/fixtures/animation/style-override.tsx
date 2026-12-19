import { mount, View } from "nsh";
import { AbsoluteFill, Animate, Composition, Easing } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Animate in="fade" inFrames={10} easing={Easing.linear} style={{ position: "absolute", left: 20, top: 20, opacity: 0.5 }}>
        <View style={{ width: 40, height: 40, backgroundColor: "#ffffff" }} />
      </Animate>
      <Animate in="fade" inFrames={10} easing={Easing.linear} style={{ position: "absolute", left: 80, top: 20, transform: "translateX(30px)" }}>
        <View style={{ width: 40, height: 40, backgroundColor: "#ffffff" }} />
      </Animate>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="style-override" width={160} height={80} fps={30} durationInFrames={20} component={Scene} />);
