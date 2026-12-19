import { mount, View } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ justifyContent: "center", alignItems: "center" }}>
      <View style={{ width: 120, height: 80, backgroundColor: "#ffffff", boxShadow: "0 0 24px #ffffff", opacity: 0.5 }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="glow" width={320} height={200} fps={30} durationInFrames={1} background="#000000" component={Scene} />);
