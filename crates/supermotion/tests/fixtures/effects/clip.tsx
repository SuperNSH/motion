import { mount, View } from "nsh";
import { AbsoluteFill, ClipTo, Composition } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <ClipTo circle={1} style={{ position: "absolute", left: 0, top: 0, width: 200, height: 200 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 200, height: 200, backgroundColor: "#ff0000" }} />
      </ClipTo>
      <ClipTo rounded={60} style={{ position: "absolute", left: 200, top: 0, width: 200, height: 200 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 200, height: 200, backgroundColor: "#ff0000" }} />
      </ClipTo>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="clip" width={400} height={200} fps={30} durationInFrames={10} component={Scene} />);
