import { mount, Text, View } from "nsh";
import {
  AbsoluteFill,
  Animate,
  Composition,
  Counter,
  Schema,
  Sequence,
  Watermark,
  interpolate,
  useCurrentFrame,
  useVideoConfig,
  stylePresets,
  ThemeProvider,
  type StyleId,
} from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 420;

const STYLE: StyleId = "signal-magazine";
const S = stylePresets[STYLE];

const BACKGROUND = S.palette.ground;
const INK = S.palette.ink;
const GOLD = S.palette.accent;
const MINT = S.palette.series[1];
const MUTED = S.palette.inkMuted;
const DISPLAY = S.typography.displayFamily;
const EYEBROW = "YEAR IN RENDERS";
const CLOSING = "Thanks for a year of frames.";
const STAT_FRAMES = 100;
const COUNT_FRAMES = 60;
const MAX_NUMBER_SIZE = 280;
const DIGIT_EM = 0.64;
const CLOSING_PUSH_TO = 1.03;

const statsSchema = Schema.object({
  year: Schema.string({ maxLength: 8, default: "2026" }),
  frames: Schema.number({ min: 0, max: 1000000000, integer: true, default: 1284000 }),
  videos: Schema.number({ min: 0, max: 1000000000, integer: true, default: 412 }),
  templates: Schema.number({ min: 0, max: 1000, integer: true, default: 20 }),
});

type Props = ReturnType<typeof statsSchema.parse>;

function framePad(width: number, height: number): number {
  return Math.round(Math.min(width, height) * 0.08);
}

function numberSize(value: number, available: number): number {
  const digits = String(Math.floor(Math.abs(value))).length;
  const characters = digits + Math.floor((digits - 1) / 3);
  return Math.min(MAX_NUMBER_SIZE, available / (characters * DIGIT_EM));
}

function Stat(props: { value: number; label: string; unit: string }) {
  const { width, height } = useVideoConfig();
  const size = numberSize(props.value, width - framePad(width, height) * 2);
  return (
    <AbsoluteFill style={{ justifyContent: "center", alignItems: "center" }}>
      <Animate out="fade" outFrames={12}>
        <View style={{ alignItems: "center", gap: 18 }}>
          <Animate in="fade-up" inFrames={18}>
            <Counter from={0} to={props.value} durationInFrames={COUNT_FRAMES} separators="," color={GOLD} fontSize={size} fontWeight={800} letterSpacing={-6} />
          </Animate>
          <Animate in="fade-up" inFrames={18} delay={8}>
            <View style={{ alignItems: "center", gap: 10 }}>
              <Text style={{ color: MINT, fontFamily: DISPLAY, fontSize: 48, fontWeight: S.typography.displayWeight }}>{props.unit}</Text>
              <Text style={{ color: MUTED, fontFamily: S.typography.bodyFamily, fontSize: 34, fontWeight: 500 }}>{props.label}</Text>
            </View>
          </Animate>
        </View>
      </Animate>
    </AbsoluteFill>
  );
}

function Closing(props: { frames: number }) {
  const frame = useCurrentFrame();
  const { height, width } = useVideoConfig();
  const pad = framePad(width, height);
  const push = () => interpolate(frame(), [0, props.frames], [1, CLOSING_PUSH_TO], { extrapolateLeft: "clamp", extrapolateRight: "clamp" });
  return (
    <AbsoluteFill style={{ justifyContent: "center", alignItems: "center", padding: pad }}>
      <View style={{ transform: `scale(${push()})` }}>
        <Animate in="fade-up" inFrames={20}>
          <Text style={{ color: INK, fontFamily: DISPLAY, fontSize: 96, fontWeight: S.typography.displayWeight, letterSpacing: -2, textAlign: "center" }}>{CLOSING}</Text>
        </Animate>
      </View>
    </AbsoluteFill>
  );
}

function Video(props: Props) {
  const { height, width } = useVideoConfig();
  const pad = framePad(width, height);
  return (
    <AbsoluteFill style={{ backgroundColor: BACKGROUND, padding: pad }}>
      <Animate in="fade-down" inFrames={18}>
        <Text style={{ color: MINT, fontFamily: S.typography.monoFamily, fontSize: 32, fontWeight: 600, letterSpacing: 6 }}>{`${EYEBROW} · ${props.year}`}</Text>
      </Animate>
      <Sequence from={30} durationInFrames={STAT_FRAMES}>
        <Stat value={props.frames} unit="frames" label="rendered from TSX" />
      </Sequence>
      <Sequence from={30 + STAT_FRAMES} durationInFrames={STAT_FRAMES}>
        <Stat value={props.videos} unit="videos" label="shipped by the team" />
      </Sequence>
      <Sequence from={30 + STAT_FRAMES * 2} durationInFrames={STAT_FRAMES}>
        <Stat value={props.templates} unit="templates" label="ready to start from" />
      </Sequence>
      <Sequence from={30 + STAT_FRAMES * 3} durationInFrames={DURATION - 30 - STAT_FRAMES * 3}>
        <Closing frames={DURATION - 30 - STAT_FRAMES * 3} />
      </Sequence>
      <Watermark text="supermotion.fyi" corner="bottom-right" theme={{ foreground: MUTED }} />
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
  <Composition id="main" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} schema={statsSchema} component={Styled} />
));
