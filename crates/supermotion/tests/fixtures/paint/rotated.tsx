import { mount, View } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ justifyContent: "center", alignItems: "center" }}>
      <View style={{ width: 200, height: 100, backgroundColor: "#ffffff", opacity: 0.5, transform: "scaleX(-1) rotate(30deg)" }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="rotated" width={640} height={360} fps={30} durationInFrames={1} background="#000000" component={Scene} />);
