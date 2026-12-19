import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Effects } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Effects chain={[]}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 96, height: 48, backgroundImage: "linear-gradient(90deg, #ff4020, #2060ff)" }} />
      </Effects>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="empty_chain" width={96} height={48} fps={30} durationInFrames={10} component={Scene} />);
