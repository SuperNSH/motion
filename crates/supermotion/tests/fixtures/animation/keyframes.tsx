import { mount, View } from "nsh";
import { AbsoluteFill, Composition, keyframes, useCurrentFrame } from "supermotion";

const WIDTH = keyframes([{ at: 0, value: 0 }, { at: 10, value: 100 }]);
const COLOUR = keyframes([{ at: 0, value: "#ff0000" }, { at: 10, value: "#0000ff" }]);
const HELD = keyframes([{ at: 5, value: 20 }, { at: 5, value: 40 }, { at: 15, value: 80 }]);

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <View style={{ position: "absolute", left: 0, top: 0, width: WIDTH(frame()), height: 20, backgroundColor: "#ffffff" }} />
      <View style={{ position: "absolute", left: 0, top: 30, width: 100, height: 20, backgroundColor: COLOUR(frame()) }} />
      <View style={{ position: "absolute", left: 0, top: 60, width: HELD(frame()), height: 20, backgroundColor: "#ffffff" }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="keyframes" width={200} height={80} fps={30} durationInFrames={30} component={Scene} />);
