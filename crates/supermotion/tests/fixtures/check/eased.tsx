import { mount, View } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  const progress = Math.min(1, Math.max(0, (frame() - 30) / 60));
  const eased = progress < 0.5 ? 4 * progress * progress * progress : 1 - Math.pow(-2 * progress + 2, 3) / 2;
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1220" }}>
        <View style={{ position: "absolute", left: 16 + eased * 240, top: 110, width: 48, height: 28, borderRadius: 6, backgroundColor: "#38bdf8", opacity: 1 }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="main" width={320} height={180} fps={30} durationInFrames={120} component={Scene} />);
