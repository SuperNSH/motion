import { mount, Text, View } from "nsh";
import { AbsoluteFill, BlurRevealText, Composition, GlassPill, GlossyJelly, GooeyMorph, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#04060c" }}>
      <GlossyJelly
        kind="pin"
        width={200}
        height={200}
        colorMode="polar"
        colors={["#ffe9a8", "#ffb340", "#c2410c"]}
        colorAngle={() => frame() * 3}
        scale={() => 1 + frame() * 0.01}
      />
      <GooeyMorph
        from="pin"
        to="bag"
        progress={() => frame() / 8}
        width={200}
        height={200}
        style={{ position: "absolute", left: 210, top: 0 }}
        fromColors={["#a7f3d0", "#10b981", "#065f46"]}
        toColors={["#fde68a", "#f59e0b", "#b45309"]}
      />
      <GlassPill
        theme="dark"
        width={260}
        height={80}
        rimColor="#22c55e"
        rimIntensity={() => 0.8 + frame() * 0.04}
        style={{ position: "absolute", left: 20, top: 240 }}
      >
        <BlurRevealText
          text="Shopping for you"
          progress={() => frame() / 8}
          style={{ fontSize: 24, fontWeight: 600, color: "#f8fafc" }}
        />
      </GlassPill>
      <View style={{ position: "absolute", left: 320, top: 260 }}>
        <Text style={{ color: "#64748b", fontSize: 18 }}>determinism</Text>
      </View>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="scene" width={480} height={360} fps={30} durationInFrames={9} background="#04060c" component={Scene} />
));