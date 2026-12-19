import { mount, View } from "nsh";
import { AbsoluteFill, BlurRevealText, Composition, GlassPill, GlossyJelly, GooeyMorph } from "supermotion";

const PIN_COLORS = ["#ffe9a8", "#ffb340", "#c2410c"] as const;
const BAG_COLORS = ["#ffd6f5", "#c084fc", "#6d28d9"] as const;
const SPARK_COLORS = ["#a7f3d0", "#22d3ee", "#6366f1"] as const;

const ICON = 520;
const PILL_W = 700;
const PILL_H = 122;

function Scene(props: { icon: unknown; caption: string; progress: number; rim: string }) {
  return (
    <AbsoluteFill style={{ backgroundColor: "#05070f" }}>
      <View
        style={{
          position: "absolute",
          left: 190,
          top: 120,
          width: 700,
          height: 700,
          borderRadius: 350,
          backgroundColor: "rgba(59, 130, 246, 0.12)",
          filter: "blur(90px)",
        }}
      />
      <View style={{ position: "absolute", left: 540 - ICON / 2, top: 150, width: ICON, height: ICON }}>
        {props.icon}
      </View>
      <View style={{ position: "absolute", left: 540 - PILL_W / 2, top: 780 }}>
        <GlassPill theme="dark" width={PILL_W} height={PILL_H} rimColor={props.rim} rimIntensity={1.15}>
          <BlurRevealText
            text={props.caption}
            progress={props.progress}
            style={{ fontSize: 48, fontWeight: 700, color: "#f8fafc" }}
          />
        </GlassPill>
      </View>
    </AbsoluteFill>
  );
}

mount(() => [
  <Composition
    id="proof-1"
    width={1080}
    height={1080}
    fps={30}
    durationInFrames={1}
    background="#05070f"
    component={() => (
      <Scene
        rim="#22c55e"
        progress={0.65}
        caption="Planning your route"
        icon={
          <GlossyJelly kind="pin" width={ICON} height={ICON} colorMode="polar" colors={PIN_COLORS} glow={0.5} scale={1.05} />
        }
      />
    )}
  />,
  <Composition
    id="proof-2"
    width={1080}
    height={1080}
    fps={30}
    durationInFrames={1}
    background="#05070f"
    component={() => (
      <Scene
        rim="#f59e0b"
        progress={0.4}
        caption="Planning your route"
        icon={
          <GooeyMorph
            from="pin"
            to="bag"
            progress={0.5}
            gooiness={1}
            width={ICON}
            height={ICON}
            fromColors={PIN_COLORS}
            toColors={BAG_COLORS}
            glow={0.55}
            scale={1.05}
          />
        }
      />
    )}
  />,
  <Composition
    id="proof-3"
    width={1080}
    height={1080}
    fps={30}
    durationInFrames={1}
    background="#05070f"
    component={() => (
      <Scene
        rim="#a855f7"
        progress={1}
        caption="Shopping for you"
        icon={<GlossyJelly kind="bag" width={ICON} height={ICON} colorMode="polar" colors={BAG_COLORS} glow={0.5} />}
      />
    )}
  />,
  <Composition
    id="proof-4"
    width={1080}
    height={1080}
    fps={30}
    durationInFrames={1}
    background="#05070f"
    component={() => (
      <Scene
        rim="#22d3ee"
        progress={1}
        caption="Done!"
        icon={
          <GlossyJelly kind="sparkle" width={ICON} height={ICON} colorMode="iridescent" colors={SPARK_COLORS} glow={0.6} />
        }
      />
    )}
  />,
]);