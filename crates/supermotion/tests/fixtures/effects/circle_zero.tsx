import { mount, View } from "nsh";
import { AbsoluteFill, ClipTo, Composition } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <ClipTo circle={0} style={{ position: "absolute", left: 0, top: 0, width: 96, height: 96 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 96, height: 96, backgroundColor: "#ff0000" }} />
      </ClipTo>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="circle_zero" width={96} height={96} fps={30} durationInFrames={2} component={Scene} />);
