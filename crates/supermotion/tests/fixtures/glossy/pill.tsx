import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, GlassPill } from "supermotion";

function Screen() {
  return (
    <AbsoluteFill style={{ alignItems: "center", justifyContent: "center" }}>
      <GlassPill theme="dark" width={260} height={76} rimColor="#22c55e" rimIntensity={1.4}>
        <Text style={{ color: "#f8fafc", fontSize: 22, fontWeight: 600 }}>Routing</Text>
      </GlassPill>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="pill"
    width={320}
    height={160}
    fps={30}
    durationInFrames={4}
    background="#facc15"
    component={Screen}
  />
));