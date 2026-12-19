import { mount, Text, View, type JSX } from "nsh";
import {
  AbsoluteFill,
  Animate,
  BarChart,
  CallToAction,
  Composition,
  Schema,
  linearTiming,
  useVideoConfig,
  transitionSeries,
  type TransitionItem,
  stylePresets,
  ThemeProvider,
  type StyleId,
} from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const SLIDE_FRAMES = 120;
const TRANSITION_FRAMES = 15;
const DURATION = 540;

const STYLE: StyleId = "swiss-precision";
const S = stylePresets[STYLE];

const PAPER = S.palette.ground;
const INK = S.palette.ink;
const MUTED = S.palette.inkMuted;
const ACCENT = S.palette.accent;
const ACCENT_TEXT = S.palette.accent;
const DISPLAY = S.typography.displayFamily;
const PROBLEM_STAT = "3 days";
const PROBLEM = "Video teams wait days for every render";
const SOLUTION = "Render from TSX in seconds";
const SOLUTION_POINTS = ["Every frame is a pure function", "Batches render on any machine", "Checks run before the render"];
const TRACTION_TITLE = "Renders per month, in thousands";
const TRACTION_MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun"];
const TRACTION_VALUES = [12, 19, 27, 36, 48, 61];
const ASK_LABEL = "Start a free render";
const SLIDE_PADDING = 150;

const pitchSchema = Schema.object({
  company: Schema.string({ minLength: 1, maxLength: 40, default: "Lumen Frames" }),
  tagline: Schema.string({ maxLength: 90, default: "Motion video from code, rendered anywhere" }),
  raise: Schema.string({ maxLength: 40, default: "Raising $2M seed" }),
});

type Props = ReturnType<typeof pitchSchema.parse>;

function Slide(props: { kicker: string; children: JSX.Element }) {
  return (
    <AbsoluteFill style={{ backgroundColor: PAPER, padding: SLIDE_PADDING, flexDirection: "column", justifyContent: "center", gap: 56 }}>
      <Animate in="fade-up" inFrames={16}>
        <Text style={{ color: ACCENT_TEXT, fontFamily: S.typography.monoFamily, fontSize: 30, fontWeight: 700, letterSpacing: 6 }}>{props.kicker}</Text>
      </Animate>
      {props.children}
    </AbsoluteFill>
  );
}

function companySize(company: string, available: number): number {
  const longestWord = Math.max(...company.split(" ").map((word) => word.length));
  return Math.max(48, Math.min(160, Math.floor(available / (longestWord * 0.56))));
}

function Title(props: Props) {
  const { width, height } = useVideoConfig();
  const available = width - SLIDE_PADDING * 2;
  return (
    <AbsoluteFill style={{ backgroundColor: INK, padding: SLIDE_PADDING, flexDirection: "column", justifyContent: "center", gap: 36 }}>
      <Animate in="fade-up" inFrames={20}>
        <Text style={{ color: PAPER, fontFamily: DISPLAY, fontSize: companySize(props.company, available), fontWeight: S.typography.displayWeight, letterSpacing: -5 }}>{props.company}</Text>
      </Animate>
      <Animate in="fade-up" inFrames={20} delay={10}>
        <Text style={{ color: ACCENT, fontFamily: S.typography.bodyFamily, fontSize: 50, fontWeight: 500 }}>{props.tagline}</Text>
      </Animate>
    </AbsoluteFill>
  );
}

function Problem() {
  return (
    <Slide kicker="THE PROBLEM">
      <View style={{ gap: 28 }}>
        <Animate in="fade-up" inFrames={20} delay={6}>
          <Text style={{ color: INK, fontFamily: DISPLAY, fontSize: 120, fontWeight: S.typography.displayWeight, letterSpacing: -4 }}>{PROBLEM_STAT}</Text>
        </Animate>
        <Animate in="fade-up" inFrames={20} delay={14}>
          <Text style={{ color: MUTED, fontSize: 56, fontWeight: 600 }}>{PROBLEM}</Text>
        </Animate>
      </View>
    </Slide>
  );
}

function Solution() {
  return (
    <Slide kicker="THE SOLUTION">
      <View style={{ gap: 30 }}>
        <Animate in="fade-up" inFrames={20} delay={6}>
          <Text style={{ color: INK, fontFamily: DISPLAY, fontSize: 100, fontWeight: S.typography.displayWeight, letterSpacing: -3 }}>{SOLUTION}</Text>
        </Animate>
        {SOLUTION_POINTS.map((point, index) => (
          <Animate in="fade-right" inFrames={16} delay={24 + index * 12}>
            <Text style={{ color: MUTED, fontSize: 44, fontWeight: 500 }}>{`${index + 1}. ${point}`}</Text>
          </Animate>
        ))}
      </View>
    </Slide>
  );
}

function Traction() {
  const { width, height } = useVideoConfig();
  return (
    <Slide kicker="TRACTION">
      <View style={{ gap: 36 }}>
        <Animate in="fade-up" inFrames={18} delay={4}>
          <Text style={{ color: INK, fontFamily: DISPLAY, fontSize: 64, fontWeight: S.typography.displayWeight }}>{TRACTION_TITLE}</Text>
        </Animate>
        <BarChart
          categories={TRACTION_MONTHS}
          series={[{ name: "Renders", values: TRACTION_VALUES, color: ACCENT }]}
          width={width - SLIDE_PADDING * 2}
          height={Math.round(height * 0.42)}
          legend={false}
        />
      </View>
    </Slide>
  );
}

function Ask(props: Props) {
  return (
    <Slide kicker="THE ASK">
      <View style={{ gap: 44 }}>
        <Animate in="fade-up" inFrames={20} delay={6}>
          <Text style={{ color: INK, fontFamily: DISPLAY, fontSize: 120, fontWeight: S.typography.displayWeight, letterSpacing: -4 }}>{props.raise}</Text>
        </Animate>
        <Animate in="fade-up" inFrames={18} delay={24}>
          <CallToAction label={ASK_LABEL} theme={{ accent: ACCENT_TEXT, background: S.palette.accentInk }} />
        </Animate>
      </View>
    </Slide>
  );
}

function Deck(props: Props) {
  const transition = { type: "blur" as const, timing: linearTiming({ durationInFrames: TRANSITION_FRAMES }) };
  const items: TransitionItem[] = [
    { durationInFrames: SLIDE_FRAMES, component: () => <Title company={props.company} tagline={props.tagline} raise={props.raise} /> },
    { durationInFrames: SLIDE_FRAMES, component: () => <Problem />, transition },
    { durationInFrames: SLIDE_FRAMES, component: () => <Solution />, transition },
    { durationInFrames: SLIDE_FRAMES, component: () => <Traction />, transition },
    { durationInFrames: SLIDE_FRAMES, component: () => <Ask company={props.company} tagline={props.tagline} raise={props.raise} />, transition },
  ];
  return <AbsoluteFill style={{ backgroundColor: PAPER }}>{transitionSeries(items)}</AbsoluteFill>;
}

function Styled(props: Props) {
  return (
    <ThemeProvider theme={STYLE}>
      <Deck {...props} />
    </ThemeProvider>
  );
}

mount(() => (
  <Composition id="main" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} schema={pitchSchema} component={Styled} />
));
