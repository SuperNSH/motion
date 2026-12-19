import { mount, Text, View } from "nsh";
import {
  AbsoluteFill,
  Composition,
  EndScreen,
  ProgressBar,
  Sequence,
  StatCard,
  TitleCard,
  Watermark,
  spring,
  useCurrentFrame,
  useVideoConfig,
  stylePresets,
  ThemeProvider,
  type StyleId,
} from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 360;

const STYLE: StyleId = "swiss-precision";
const S = stylePresets[STYLE];

const DATA = [
  { label: "Jan", value: 42 },
  { label: "Feb", value: 58 },
  { label: "Mar", value: 51 },
  { label: "Apr", value: 73 },
  { label: "May", value: 88 },
  { label: "Jun", value: 96 },
];

const PEAK = Math.max(...DATA.map((point) => point.value));

function Bars() {
  const frame = useCurrentFrame();
  const { width, height, fps } = useVideoConfig();
  const unit = Math.min(width, height) / 1080;
  const plot = Math.min(width * 0.8, height * 0.55);
  const barWidth = plot / DATA.length - 28 * unit;
  return (
    <View style={{ flexDirection: "row", alignItems: "flex-end", gap: 28 * unit, height: plot }}>
      {DATA.map((point, index) => (
        <View style={{ width: barWidth, alignItems: "center", gap: 14 * unit, justifyContent: "flex-end" }}>
          <Text style={{ color: S.palette.ink, fontSize: 26 * unit, fontWeight: 600, opacity: spring({ frame: frame() - 12 - index * 5, fps }) }}>
            {String(point.value)}
          </Text>
          <View
            style={{
              width: barWidth,
              height: plot * 0.8 * (point.value / PEAK) * spring({ frame: frame() - 8 - index * 5, fps, config: { stiffness: 120, damping: 18 } }),
              borderRadius: 12 * unit,
              backgroundColor: index === DATA.length - 1 ? S.palette.accent : S.palette.surfaceAlt,
            }}
          />
          <Text style={{ color: S.palette.inkMuted, fontSize: 22 * unit }}>{point.label}</Text>
        </View>
      ))}
    </View>
  );
}

function Video() {
  const { width, height } = useVideoConfig();
  const unit = Math.min(width, height) / 1080;
  return (
    <AbsoluteFill style={{ backgroundColor: S.palette.ground }}>
      <Sequence from={0} durationInFrames={90}>
        <AbsoluteFill style={{ justifyContent: "center", padding: 120 * unit }}>
          <TitleCard title="Monthly renders" subtitle="Frames rendered, in thousands" eyebrow="CHART" durationInFrames={90} />
        </AbsoluteFill>
      </Sequence>
      <Sequence from={90} durationInFrames={210}>
        <AbsoluteFill style={{ justifyContent: "center", alignItems: "center", gap: 56 * unit, padding: 96 * unit }}>
          <StatCard value={PEAK} suffix="k" label="Peak month" durationInFrames={210} />
          <Bars />
        </AbsoluteFill>
      </Sequence>
      <Sequence from={300} durationInFrames={60}>
        <AbsoluteFill>
          <EndScreen title="Chart your data" subtitle="Edit DATA and render again" durationInFrames={60} />
        </AbsoluteFill>
      </Sequence>
      <ProgressBar position="bottom" height={6} />
      <Watermark text="supermotion.fyi" corner="top-right" />
    </AbsoluteFill>
  );
}

function Styled() {
  return (
    <ThemeProvider theme={STYLE}>
      <Video />
    </ThemeProvider>
  );
}

mount(() => (
  <Composition id="main" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} component={Styled} />
));
