import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Effects, Fx } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Effects chain={[Fx.tiltShift({ focus: 0.5, range: 0.1, blur: 10 })]} style={{ position: "absolute", left: 0, top: 0, width: 200, height: 200 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 200, height: 200, backgroundImage: "repeating-linear-gradient(90deg, #000000 0px, #000000 4px, #ffffff 4px, #ffffff 8px)" }} />
      </Effects>
      <Effects chain={[Fx.lensBlur({ radius: 10 })]} style={{ position: "absolute", left: 200, top: 0, width: 200, height: 200 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 200, height: 200, backgroundImage: "repeating-linear-gradient(90deg, #000000 0px, #000000 4px, #ffffff 4px, #ffffff 8px)" }} />
      </Effects>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="tilt-shift" width={400} height={200} fps={30} durationInFrames={4} component={Scene} />);
