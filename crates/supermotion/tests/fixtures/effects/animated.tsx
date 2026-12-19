import { mount, View } from "nsh";
import { AbsoluteFill, ClipTo, Composition, Effects, Fx, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Effects chain={[Fx.invert(Math.min(1, frame() / 30))]} style={{ position: "absolute", left: 0, top: 0, width: 48, height: 48 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 48, height: 48, backgroundColor: "#ff0000" }} />
      </Effects>
      <ClipTo circle={0.1 + frame() / 200} style={{ position: "absolute", left: 48, top: 0, width: 48, height: 48 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 48, height: 48, backgroundColor: "#00ff00" }} />
      </ClipTo>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="animated" width={96} height={48} fps={30} durationInFrames={61} component={Scene} />);
