import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Effects, Fx } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Effects chain={[Fx.halftone()]} style={{ position: "absolute", left: 0, top: 0, width: 120, height: 120 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 120, height: 120, backgroundImage: "linear-gradient(90deg, #000000, #ffffff)" }} />
      </Effects>
      <Effects chain={[Fx.halftone({ size: 14, paper: "#ffffff", angle: 0, shape: "circle", invert: false, colorMode: "source" })]} style={{ position: "absolute", left: 120, top: 0, width: 120, height: 120 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 120, height: 120, backgroundImage: "linear-gradient(90deg, #000000, #ffffff)" }} />
      </Effects>
      <Effects chain={[Fx.halftone({ shape: "square" })]} style={{ position: "absolute", left: 240, top: 0, width: 120, height: 120 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 120, height: 120, backgroundImage: "linear-gradient(90deg, #000000, #ffffff)" }} />
      </Effects>
      <Effects chain={[Fx.halftone({ shape: "line", angle: 45, colorMode: "solid", ink: "#ff0000" })]} style={{ position: "absolute", left: 360, top: 0, width: 120, height: 120 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 120, height: 120, backgroundImage: "linear-gradient(90deg, #000000, #ffffff)" }} />
      </Effects>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="halftone" width={480} height={120} fps={30} durationInFrames={4} component={Scene} />);
