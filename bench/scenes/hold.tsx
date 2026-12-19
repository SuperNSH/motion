import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, Easing, interpolate, Sequence, useCurrentFrame } from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 150;
const SLIDE_FRAMES = 30;
const ENTER_FRAMES = 5;

const SLIDES = [
  { tag: "01 / OVERVIEW", title: "Static slides hold their display list", metric: "80% held", accent: "#38bdf8", bullets: ["Identical display-list hashes skip painting", "Pump repeats pooled frame buffers in place", "Zero pixel change across any painter count"] },
  { tag: "02 / LAYOUT", title: "Prefix unchanged across cues", metric: "24 / 30", accent: "#a78bfa", bullets: ["Header and backdrop chrome stay fixed", "Transition runs only over frames 0 to 5", "Held stretch emits repeated frames fast"] },
  { tag: "03 / TEXT", title: "Bundled Inter shapes deterministically", metric: "0.00 drift", accent: "#34d399", bullets: ["Fixed pixel ratio and sRGB table math", "Paragraph cache shared per painter thread", "No system font variance in default mode"] },
  { tag: "04 / ENCODE", title: "Opaque 4:2:0 uses plane conversion", metric: "1.5 B/px", accent: "#fbbf24", bullets: ["BT.709 limited-range NV12 on painters", "NEON and AVX2 SIMD lane conversion", "No unpremultiply readback unless hashed"] },
  { tag: "05 / CHECK", title: "Visual diff & check guard regressions", metric: "SSIM 1.0", accent: "#f472b6", bullets: ["Automated checks catch frozen surprises", "Contact sheets inspect every beat quickly", "Release pipeline verifies end-to-end"] },
];

const clamp01 = (value: number) => Math.min(1, Math.max(0, value));

function SlideBody(props: { slide: (typeof SLIDES)[number] }) {
  const frame = useCurrentFrame();
  const enter = () =>
    clamp01(
      interpolate(frame(), [0, ENTER_FRAMES], [0, 1], {
        extrapolateLeft: "clamp",
        extrapolateRight: "clamp",
        easing: Easing.out(Easing.cubic),
      }),
    );

  return (
    <View
      style={{
        position: "absolute",
        left: 96,
        top: 220,
        right: 96,
        bottom: 140,
        borderRadius: 32,
        padding: 64,
        backgroundColor: "#0f172a",
        borderWidth: 1,
        borderColor: "#334155",
        justifyContent: "space-between",
        opacity: enter(),
        transform: `translateY(${(1 - enter()) * 28}px)`,
      }}
    >
      <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}>
        <Text style={{ color: props.slide.accent, fontSize: 26, fontWeight: 700, letterSpacing: 3 }}>{props.slide.tag}</Text>
        <View style={{ paddingHorizontal: 24, paddingVertical: 10, borderRadius: 999, backgroundColor: "#1e293b" }}>
          <Text style={{ color: "#f8fafc", fontSize: 28, fontWeight: 700 }}>{props.slide.metric}</Text>
        </View>
      </View>

      <Text style={{ color: "#f8fafc", fontSize: 68, fontWeight: 700, lineHeight: 78 }}>{props.slide.title}</Text>

      <View style={{ gap: 22 }}>
        {props.slide.bullets.map((line) => (
          <View style={{ flexDirection: "row", alignItems: "center", gap: 18 }}>
            <View style={{ width: 12, height: 12, borderRadius: 6, backgroundColor: props.slide.accent }} />
            <Text style={{ color: "#cbd5e1", fontSize: 32 }}>{line}</Text>
          </View>
        ))}
      </View>
    </View>
  );
}

function HoldDeck() {
  return (
    <AbsoluteFill
      style={{
        backgroundColor: "#050811",
        backgroundImage: "linear-gradient(155deg, #050811 0%, #0b1328 100%)",
      }}
    >
      <View style={{ position: "absolute", left: 96, top: 88, right: 96, flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}>
        <Text style={{ color: "#f8fafc", fontSize: 34, fontWeight: 700 }}>SUPER MOTION · BENCH DECK</Text>
        <Text style={{ color: "#64748b", fontSize: 24, fontWeight: 600 }}>HELD FRAME CACHE TEST</Text>
      </View>
      <View style={{ position: "absolute", left: 96, bottom: 72, right: 96, flexDirection: "row", justifyContent: "space-between" }}>
        <Text style={{ color: "#475569", fontSize: 20 }}>1920x1080 · 30 fps · 5 slides</Text>
        <Text style={{ color: "#475569", fontSize: 20 }}>Hold ratio: 80%</Text>
      </View>
      {SLIDES.map((slide, index) => (
        <Sequence from={index * SLIDE_FRAMES} durationInFrames={SLIDE_FRAMES} name={slide.tag}>
          <SlideBody slide={slide} />
        </Sequence>
      ))}
    </AbsoluteFill>
  );
}

mount(() => <Composition id="hold" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} component={HoldDeck} />);
