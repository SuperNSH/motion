import { mount, View } from "nsh";
import { AbsoluteFill, Animate, Composition, RaceChart, Schema, interpolate, useCurrentFrame, useVideoConfig, stylePresets, ThemeProvider, type StyleId } from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 300;

const STYLE: StyleId = "risograph-cobalt";
const S = stylePresets[STYLE];
const CHART_SCALE = 1.3;
const PUSH_TO = 1.06;

const PAPER = S.palette.ground;
const TITLE = "Renders by feature, per year";
const SUBTITLE = "Frames rendered, in millions";
const PERIODS = ["2022", "2023", "2024", "2025", "2026"];
const KEYFRAMES = [
  { Charts: 3.1, Captions: 2.4, Audio: 1.2, Effects: 1.9, Video: 4.0 },
  { Charts: 4.8, Captions: 4.1, Audio: 1.6, Effects: 3.3, Video: 5.2 },
  { Charts: 6.9, Captions: 5.0, Audio: 2.7, Effects: 4.6, Video: 5.4 },
  { Charts: 8.2, Captions: 7.7, Audio: 3.9, Effects: 6.1, Video: 5.1 },
  { Charts: 10.4, Captions: 9.3, Audio: 5.5, Effects: 6.8, Video: 6.0 },
];

const barRaceSchema = Schema.object({
  top: Schema.number({ min: 2, max: 5, integer: true, default: 5 }),
});

type Props = ReturnType<typeof barRaceSchema.parse>;

function Video(props: Props) {
  const frame = useCurrentFrame();
  const { width, height } = useVideoConfig();
  const stacked = height > width;
  const pad = Math.round(Math.min(width, height) * 0.06);
  const chartWidth = Math.round((width - pad * 2) / CHART_SCALE);
  const chartHeight = Math.round((stacked ? height * 0.7 : height - pad * 2) / CHART_SCALE);
  const push = () => interpolate(frame(), [0, DURATION], [1, PUSH_TO], { extrapolateLeft: "clamp", extrapolateRight: "clamp" });
  return (
    <AbsoluteFill style={{ backgroundColor: PAPER, justifyContent: "center", alignItems: "center", padding: pad }}>
      <Animate in="fade-up" inFrames={18} style={{ transform: `scale(${CHART_SCALE})` }}>
        <View style={{ transform: `scale(${push()})` }}>
          <RaceChart
            keyframes={KEYFRAMES}
            periods={PERIODS}
            top={props.top}
            stepFrames={60}
            title={TITLE}
            subtitle={SUBTITLE}
            width={chartWidth}
            height={chartHeight}
          />
        </View>
      </Animate>
    </AbsoluteFill>
  );
}

function Styled(props: Props) {
  return (
    <ThemeProvider theme={STYLE}>
      <Video {...props} />
    </ThemeProvider>
  );
}

mount(() => (
  <Composition id="main" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} schema={barRaceSchema} component={Styled} />
));
