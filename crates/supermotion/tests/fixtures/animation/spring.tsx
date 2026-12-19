import { mount, View } from "nsh";
import { AbsoluteFill, Composition, spring, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  const bar = (top: number, progress: number) => (
    <View style={{ position: "absolute", left: 0, top, width: 300 * progress, height: 20, backgroundColor: "#ffffff" }} />
  );
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      {bar(0, spring({ frame: frame(), fps: 30, delay: 10 }))}
      {bar(30, spring({ frame: frame(), fps: 30, velocity: 3 }))}
      {bar(60, spring({ frame: frame(), fps: 30, durationInFrames: 30 }))}
      {bar(90, spring({ frame: frame(), fps: 30 }))}
    </AbsoluteFill>
  );
}

mount(() => <Composition id="spring" width={320} height={120} fps={30} durationInFrames={150} component={Scene} />);
