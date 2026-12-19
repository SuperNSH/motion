import { mount, View } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ justifyContent: "center", alignItems: "center" }}>
      <View style={{ width: 100, height: 100, backgroundColor: "#ffffff", filter: "blur(16px)" }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="blur" width={320} height={200} fps={30} durationInFrames={1} background="#000000" component={Scene} />);
