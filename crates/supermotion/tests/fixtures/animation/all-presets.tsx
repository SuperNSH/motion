import { mount, View } from "nsh";
import { AbsoluteFill, Animate, animatePresets, Composition } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      {animatePresets.map((name, index) => (
        <Animate in={name} inFrames={10} style={{ position: "absolute", left: 10 * index, top: 10 }}>
          <View style={{ width: 8, height: 8, backgroundColor: "#ffffff" }} />
        </Animate>
      ))}
    </AbsoluteFill>
  );
}

mount(() => <Composition id="presets" width={220} height={40} fps={30} durationInFrames={20} component={Scene} />);
