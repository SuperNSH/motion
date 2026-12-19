import { mount, View } from "nsh";
import { AbsoluteFill, ClipTo, Composition } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <ClipTo path="M 0 0 L 100 0 L 50 100 Z" box={[100, 100]} style={{ position: "absolute", left: 400, top: 0, width: 200, height: 200 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 200, height: 200, backgroundColor: "#ff0000" }} />
      </ClipTo>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="clip_path" width={600} height={200} fps={30} durationInFrames={10} component={Scene} />);
