import { mount, View } from "nsh";
import { AbsoluteFill, Composition, useBaked } from "supermotion";

function Scene() {
  const step = useBaked((frame: number) => (frame < 30 ? 0 : 200), { from: 0, to: 60 });
  const wave = useBaked((frame: number) => 100 + 100 * Math.sin(frame * 0.1), { from: 0, to: 600 });
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <View style={{ position: "absolute", left: 0, top: 20, width: 20, height: 20, backgroundColor: "#ffffff", translate: [step, 0] }} />
      <View style={{ position: "absolute", left: 0, top: 60, width: 20, height: 20, backgroundColor: "#ffffff", translate: [wave, 0] }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="baked" width={320} height={100} fps={30} durationInFrames={600} component={Scene} />);
