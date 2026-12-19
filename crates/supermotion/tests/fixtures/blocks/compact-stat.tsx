import { mount } from "nsh";
import { AbsoluteFill, Composition, StatCard } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#111827", justifyContent: "center", alignItems: "center" }}>
      <StatCard value={1800} label="FRAMES" countFrames={1} style={{ width: 228, height: 186 }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="compact-stat" width={1920} height={1080} fps={30} durationInFrames={10} component={Scene} />);
