import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, Img, interpolate, spring, stagger, useCurrentFrame, useVideoConfig } from "supermotion";
import orb from "./assets/orb.png";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 300;
const PROGRESS_WIDTH = 1728;

const clamp01 = (value: number) => Math.min(1, Math.max(0, value));

function Heading(props: { text: string }) {
  return (
    <Text style={{ color: "#38bdf8", fontSize: 20, fontWeight: 600, letterSpacing: 5 }}>{props.text}</Text>
  );
}

function Header() {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = () => spring({ frame: frame(), fps, durationInFrames: 34, config: { stiffness: 90, damping: 14 } });
  return (
    <View
      style={{
        gap: 16,
        opacity: clamp01(enter()),
        transform: `translateY(${(1 - enter()) * 40}px)`,
      }}
    >
      <Heading text="SUPERMOTION · PAINT" />
      <Text style={{ color: "#f8fafc", fontSize: 72, fontWeight: 700, lineHeight: 82, letterSpacing: -1 }}>
        Faded, glowing and rotated layers
      </Text>
      <Text style={{ color: "#94a3b8", fontSize: 26, lineHeight: 36 }}>
        Fades, blurs, shadows, rotations and one shared photo, painted frame by frame.
      </Text>
    </View>
  );
}

function Column(props: { label: string; title: string; children: JSX.Element[] }) {
  return (
    <View style={{ width: 384, gap: 22 }}>
      <View style={{ gap: 8 }}>
        <Heading text={props.label} />
        <Text style={{ color: "#f8fafc", fontSize: 38, fontWeight: 700 }}>{props.title}</Text>
      </View>
      {props.children}
    </View>
  );
}

function FadeCard(props: { index: number; hold: number; color: string; title: string; detail: string }) {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = () =>
    spring({ frame: frame() - 20 - stagger(props.index, 9), fps, durationInFrames: 30, config: { stiffness: 110, damping: 16 } });
  return (
    <View
      style={{
        width: "100%",
        height: 120,
        borderRadius: 24,
        padding: 24,
        justifyContent: "center",
        gap: 6,
        backgroundColor: "#0f172a",
        borderWidth: 1.5,
        borderColor: "#ffffff1f",
        boxShadow: "0 24px 48px #00000080",
        opacity: clamp01(enter()) * props.hold,
        transform: `translateX(${(1 - enter()) * 80}px)`,
      }}
    >
      <Text style={{ color: props.color, fontSize: 18, fontWeight: 600, letterSpacing: 3 }}>{props.title}</Text>
      <Text style={{ color: "#e2e8f0", fontSize: 30, fontWeight: 600 }}>{props.detail}</Text>
    </View>
  );
}

function Glow() {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = () => spring({ frame: frame() - 30, fps, durationInFrames: 40, config: { stiffness: 80, damping: 18 } });
  const blur = () => interpolate(frame(), [0, DURATION], [56, 30], { extrapolateRight: "clamp" });
  return (
    <View
      style={{
        width: 280,
        height: 280,
        borderRadius: 140,
        backgroundColor: "#38bdf8",
        opacity: 0.55 * clamp01(enter()),
        filter: `blur(${blur()}px)`,
      }}
    />
  );
}

function Photo() {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = () => spring({ frame: frame() - 40, fps, durationInFrames: 36, config: { stiffness: 90, damping: 15 } });
  return (
    <View style={{ width: 300, height: 300, alignItems: "center", justifyContent: "center" }}>
      <View style={{ position: "absolute", width: 300, height: 300, alignItems: "center", justifyContent: "center" }}>
        <Glow />
      </View>
      <Img
        src={orb}
        style={{
          width: 240,
          height: 240,
          borderRadius: 56,
          opacity: clamp01(enter()),
          transform: `scale(${0.9 + 0.1 * clamp01(enter())})`,
        }}
      />
    </View>
  );
}

function Spinner() {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = () => spring({ frame: frame() - 50, fps, durationInFrames: 36, config: { stiffness: 90, damping: 15 } });
  const turn = () => interpolate(frame(), [0, DURATION - 1], [-8, 24], { extrapolateRight: "clamp" });
  return (
    <View style={{ width: 300, height: 300, alignItems: "center", justifyContent: "center" }}>
      <View
        style={{
          width: 240,
          height: 240,
          borderRadius: 44,
          padding: 28,
          justifyContent: "space-between",
          backgroundColor: "#1e293b",
          backgroundImage: "linear-gradient(160deg, #38bdf850 0%, #a78bfa30 100%)",
          opacity: clamp01(enter()),
          transform: `rotate(${turn()}deg) scaleX(-1)`,
        }}
      >
        <View style={{ width: 56, height: 56, borderRadius: 18, backgroundColor: "#f472b6" }} />
        <Text style={{ color: "#f8fafc", fontSize: 30, fontWeight: 700 }}>scaleX(-1)</Text>
      </View>
    </View>
  );
}

function PhotoGrid() {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = (index: number) =>
    spring({ frame: frame() - 60 - stagger(index, 3), fps, durationInFrames: 26, config: { stiffness: 120, damping: 16 } });
  return (
    <View style={{ width: 354, gap: 12 }}>
      {[0, 1, 2, 3].map((row) => (
        <View style={{ flexDirection: "row", gap: 12 }}>
          {[0, 1, 2].map((column) => {
            const index = row * 3 + column;
            return (
              <Img
                src={orb}
                style={{
                  width: 110,
                  height: 110,
                  borderRadius: 26,
                  opacity: clamp01(enter(index)) * (0.45 + 0.55 * Math.abs(Math.sin(frame() / 18 + index))),
                  filter: `blur(${interpolate(frame(), [0, DURATION], [0, 3], { extrapolateRight: "clamp" })}px)`,
                }}
              />
            );
          })}
        </View>
      ))}
    </View>
  );
}

function ProgressBar() {
  const frame = useCurrentFrame();
  return (
    <View style={{ width: PROGRESS_WIDTH, height: 6, borderRadius: 3, backgroundColor: "#1e293b" }}>
      <View
        style={{
          width: interpolate(frame(), [0, DURATION - 1], [0, PROGRESS_WIDTH], { extrapolateRight: "clamp" }),
          height: 6,
          borderRadius: 3,
          backgroundColor: "#38bdf8",
        }}
      />
    </View>
  );
}

function Reel() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#060814", padding: 96, justifyContent: "space-between" }}>
      <Header />
      <View style={{ flex: 1, justifyContent: "center" }}>
        <View style={{ flexDirection: "row", gap: 56, alignItems: "flex-start" }}>
          <Column label="LAYERS · OPACITY" title="Fades that hold">
            <FadeCard index={0} hold={0.25} color="#38bdf8" title="OPACITY 0.25" detail="Fades in, then holds" />
            <FadeCard index={1} hold={0.5} color="#a78bfa" title="OPACITY 0.5" detail="Halfway, then holds" />
            <FadeCard index={2} hold={1} color="#f472b6" title="SHADOW" detail="Soft drop shadow" />
            <FadeCard index={3} hold={1} color="#34d399" title="RADIUS 24" detail="Rounded corners" />
          </Column>
          <Column label="LAYERS · FILTERS" title="Blur past its box">
            <Photo />
          </Column>
          <Column label="TRANSFORMS" title="Rotate and mirror">
            <Spinner />
          </Column>
          <Column label="IMAGES" title="Decoded once">
            <PhotoGrid />
          </Column>
        </View>
      </View>
      <ProgressBar />
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="paint" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} component={Reel} />
));
