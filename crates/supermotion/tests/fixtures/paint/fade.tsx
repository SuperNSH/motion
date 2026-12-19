import { mount, View } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill>
      <View style={{ position: "absolute", left: 420, top: 230, width: 120, height: 70, backgroundColor: "#ffffff", boxShadow: "0 0 20px #ffffff", opacity: 0.5 }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="fade" width={640} height={360} fps={30} durationInFrames={1} background="#000000" component={Scene} />);
