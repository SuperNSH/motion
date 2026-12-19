import { mount, View } from "nsh";
import { AbsoluteFill, ClipTo, Composition } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <ClipTo path="M 1e1 10 L 9e1 10 L 90 90 L 10 90 Z" box={[100, 100]} style={{ position: "absolute", left: 0, top: 0, width: 100, height: 100 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 100, height: 100, backgroundColor: "#ff0000" }} />
      </ClipTo>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="path_exponent" width={100} height={100} fps={30} durationInFrames={2} component={Scene} />);
