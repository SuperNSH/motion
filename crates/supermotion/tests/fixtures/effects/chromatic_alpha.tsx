import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Effects, Fx } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Effects chain={[Fx.chromaticAberration(20)]} style={{ position: "absolute", left: 0, top: 0, width: 200, height: 200 }}>
        <View style={{ position: "absolute", left: 40, top: 40, width: 40, height: 40, backgroundColor: "#ffffff" }} />
      </Effects>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="chromatic-alpha" width={200} height={200} fps={30} durationInFrames={4} component={Scene} />);
