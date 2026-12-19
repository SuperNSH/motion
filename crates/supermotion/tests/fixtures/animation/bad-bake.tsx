import { mount, View } from "nsh";
import { AbsoluteFill, Composition, useBaked } from "supermotion";

function Scene() {
  const wave = useBaked((frame: number) => frame % 7, { from: 0, to: 30000 });
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <View style={{ position: "absolute", left: 0, top: 20, width: 20, height: 20, backgroundColor: "#ffffff", translate: [wave, 0] }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="bad-bake" width={320} height={100} fps={30} durationInFrames={30001} component={Scene} />);
