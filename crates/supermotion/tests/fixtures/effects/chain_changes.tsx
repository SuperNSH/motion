import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Effects, Fx, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Effects chain={frame() < 5 ? [Fx.blur(2)] : [Fx.blur(2), Fx.invert()]} style={{ position: "absolute", left: 0, top: 0, width: 96, height: 96 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 96, height: 96, backgroundColor: "#ff0000" }} />
      </Effects>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="chain_changes" width={96} height={96} fps={30} durationInFrames={12} component={Scene} />);
