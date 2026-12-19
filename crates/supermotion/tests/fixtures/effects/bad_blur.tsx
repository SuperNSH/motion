import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Effects, Fx } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Effects chain={[Fx.blur(-1)]}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 48, height: 48, backgroundColor: "#ff0000" }} />
      </Effects>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="bad_blur" width={96} height={48} fps={30} durationInFrames={10} component={Scene} />);
