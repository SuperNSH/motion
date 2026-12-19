import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, interpolate, spring, useCurrentFrame, useVideoConfig } from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 300;
const COLUMNS = 4;
const CONTENT_WIDTH = 1728;
const GAP = 24;
const CARD_WIDTH = (CONTENT_WIDTH - (COLUMNS - 1) * GAP) / COLUMNS;
const CARD_HEIGHT = 176;
const TOP = 224;

type Feature = { title: string; detail: string };

const FEATURES: Feature[] = [
  { title: "H.264 speed and tune", detail: "--preset slow --tune film" },
  { title: "10-bit colour", detail: "--pixel-format yuv420p10 for a 10-bit H.264 or HEVC file" },
  { title: "HEVC rate and GOP", detail: "--codec hevc --max-rate 12M --gop 60" },
  { title: "AV1 in Matroska", detail: "--codec av1 writes .mkv through libsvtav1" },
  { title: "VP9, faster", detail: "threads, tile columns and cpu-used are set by default" },
  { title: "ProRes family", detail: "--codec prores-proxy, prores-lt, prores-422 or prores-hq" },
  { title: "Animated WebP", detail: "--codec webp writes a lossy .webp animation" },
  { title: "Animated PNG", detail: "--codec apng writes .apng with every frame" },
  { title: "Loop count", detail: "--loop-count 3 plays a GIF, WebP or APNG three times; 0 loops forever" },
  { title: "Audio files", detail: ".wav, .mp3 or .m4a with no picture, from the same mix" },
  { title: "Audio bitrate", detail: "--audio-bitrate 192k for AAC, Opus and MP3" },
  { title: "Muted", detail: "--muted leaves the sound out of a video" },
  { title: "Sizes", detail: "--size 720p, 1080p, 4k or WxH, keeping the proportions" },
  { title: "Draft", detail: "--draft renders half size with the fastest settings" },
  { title: "Frame sequences", detail: "frames --every 2 --image-format webp --frame-pattern" },
  { title: "Stills and crops", detail: "still --crop 0,0,1280,720 keeps one region" },
];

function Header() {
  const frame = useCurrentFrame();
  return (
    <View style={{ position: "absolute", left: 96, top: 84, width: CONTENT_WIDTH, gap: 14, opacity: interpolate(frame(), [0, 24], [0, 1], { extrapolateRight: "clamp" }) }}>
      <Text style={{ color: "#7dd3fc", fontSize: 20, fontWeight: 600, letterSpacing: 6 }}>SUPERMOTION · OUTPUT</Text>
      <Text style={{ color: "#f8fafc", fontSize: 58, fontWeight: 700, letterSpacing: -1.5 }}>One composition, every output</Text>
    </View>
  );
}

function Card(props: { index: number; feature: Feature }) {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const start = 36 + props.index * 6;
  const enter = () =>
    spring({ frame: Math.max(0, frame() - start), fps, durationInFrames: 30, config: { stiffness: 120, damping: 18 } });
  const column = props.index % COLUMNS;
  const row = Math.floor(props.index / COLUMNS);
  return (
    <View
      style={{
        position: "absolute",
        left: 96 + column * (CARD_WIDTH + GAP),
        top: TOP + row * (CARD_HEIGHT + GAP),
        width: CARD_WIDTH,
        height: CARD_HEIGHT,
        padding: 24,
        gap: 8,
        borderRadius: 18,
        borderWidth: 1,
        borderColor: "#1f2d4a",
        backgroundColor: "#111a2e",
        opacity: enter(),
        transform: `translateY(${interpolate(enter(), [0, 1], [24, 0], { extrapolateRight: "clamp" })}px)`,
      }}
    >
      <Text style={{ color: "#7dd3fc", fontSize: 18, fontWeight: 600, letterSpacing: 4 }}>
        {String(props.index + 1).padStart(2, "0")}
      </Text>
      <Text style={{ color: "#f8fafc", fontSize: 30, fontWeight: 700, letterSpacing: -0.5 }}>{props.feature.title}</Text>
      <Text style={{ color: "#94a3b8", fontSize: 19, lineHeight: 26 }}>{props.feature.detail}</Text>
    </View>
  );
}

function Progress() {
  const frame = useCurrentFrame();
  return (
    <View style={{ position: "absolute", left: 96, top: 1036, width: CONTENT_WIDTH, height: 6, borderRadius: 3, backgroundColor: "#1f2d4a" }}>
      <View style={{ width: CONTENT_WIDTH * (frame() / DURATION), height: 6, borderRadius: 3, backgroundColor: "#7dd3fc" }} />
    </View>
  );
}

function Reel() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1220" }}>
      <Header />
      {FEATURES.map((feature, index) => (
        <Card key={feature.title} index={index} feature={feature} />
      ))}
      <Progress />
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="output" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} component={Reel} />
));
