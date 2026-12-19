import { mount, Text, View } from "nsh";
import {
  AbsoluteFill,
  Animate,
  Composition,
  Schema,
  interpolate,
  interpolateColors,
  useCurrentFrame,
  useVideoConfig,
  stylePresets,
  ThemeProvider,
  type StyleId,
} from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 450;

const STYLE: StyleId = "tactile-candy";
const S = stylePresets[STYLE];

function lightness(hex: string): number {
  const value = parseInt(hex.slice(1), 16);
  return (0.2126 * ((value >> 16) & 255) + 0.7152 * ((value >> 8) & 255) + 0.0722 * (value & 255)) / 255;
}

const PAPER = S.palette.ground;
const INK = S.palette.ink;
const MUTED = S.palette.inkMuted;
const TILE_COLORS = S.palette.series.slice(0, 4);
const TILE_INK = TILE_COLORS.map((color) => (lightness(color) > 0.6 ? INK : "#ffffff"));
const LETTERS = ["A", "B", "C", "D"];
const KICKER = "QUICK QUIZ";
const TIMER_FRAMES = 150;
const OPTIONS_IN = 30;
const TIMER_START = 90;
const REVEAL = TIMER_START + TIMER_FRAMES;
const FADE_FRAMES = 12;
const FADED_TILE = S.palette.surfaceAlt;
const EXPLANATION = "Motion starts quickly and settles gently, so the eye reads the end as the answer.";

const quizSchema = Schema.object({
  question: Schema.string({ minLength: 1, maxLength: 90, default: "What does ease-out describe?" }),
  options: Schema.array(Schema.string({ maxLength: 40 }), { minItems: 2, maxItems: 4, default: ["Fast start, slow finish", "Slow start, fast finish", "No acceleration at all", "A random bounce"] }),
  answer: Schema.number({ min: 0, max: 3, integer: true, default: 0 }),
  explanation: Schema.string({ maxLength: 160, default: EXPLANATION }),
});

type Props = ReturnType<typeof quizSchema.parse>;

function Tile(props: { index: number; text: string; answer: number; width: number; height: number }) {
  const frame = useCurrentFrame();
  const correct = props.index === props.answer;
  const fade = () => (correct ? 0 : interpolate(frame(), [REVEAL, REVEAL + FADE_FRAMES], [0, 1], { extrapolateLeft: "clamp", extrapolateRight: "clamp" }));
  const background = () => interpolateColors(fade(), [0, 1], [TILE_COLORS[props.index % TILE_COLORS.length], FADED_TILE]);
  const ink = () => interpolateColors(fade(), [0, 1], [TILE_INK[props.index % TILE_INK.length], INK]);
  const pulse = () => (correct && frame() >= REVEAL ? 1 + 0.04 * Math.sin(((frame() - REVEAL) / FPS) * Math.PI * 1.6) : 1);
  return (
    <Animate in="fade-up" inFrames={14} delay={OPTIONS_IN + props.index * 8}>
      <View
        style={{
          width: props.width,
          height: props.height,
          transform: `scale(${pulse()})`,
          flexDirection: "row",
          alignItems: "center",
          gap: 28,
          paddingLeft: 36,
          paddingRight: 36,
          borderRadius: 28,
          backgroundColor: background(),
        }}
      >
        <View style={{ width: 64, height: 64, borderRadius: 32, backgroundColor: "#ffffff33", alignItems: "center", justifyContent: "center" }}>
          <Text style={{ color: ink(), fontSize: 36, fontWeight: 800 }}>{LETTERS[props.index]}</Text>
        </View>
        <View style={{ flex: 1 }}>
          <Text style={{ color: ink(), fontSize: 40, fontWeight: 700 }}>{props.text}</Text>
        </View>
      </View>
    </Animate>
  );
}

function Timer(props: { width: number }) {
  const frame = useCurrentFrame();
  const remaining = () =>
    interpolate(frame(), [TIMER_START, REVEAL], [1, 0], { extrapolateLeft: "clamp", extrapolateRight: "clamp" });
  const seconds = () => Math.max(0, Math.ceil((remaining() * TIMER_FRAMES) / FPS));
  return (
    <View style={{ flexDirection: "row", alignItems: "center", gap: 28, width: props.width }}>
      <View style={{ width: props.width - 150, height: 18, borderRadius: 9, backgroundColor: S.palette.surfaceAlt }}>
        <View style={{ width: (props.width - 150) * remaining(), height: 18, borderRadius: 9, backgroundColor: INK }} />
      </View>
      <Text style={{ color: INK, fontSize: 48, fontWeight: 800, width: 100 }}>{`${seconds()}s`}</Text>
    </View>
  );
}

function Explanation(props: { width: number; text: string }) {
  const frame = useCurrentFrame();
  return (
    <View style={{ width: props.width, opacity: interpolate(frame(), [REVEAL, REVEAL + 20], [0, 1], { extrapolateLeft: "clamp", extrapolateRight: "clamp" }) }}>
      <Text style={{ color: MUTED, fontSize: 36, fontWeight: 500 }}>{props.text}</Text>
    </View>
  );
}

function Video(props: Props) {
  if (props.answer >= props.options.length) {
    throw new Error(`quiz: answer ${props.answer} is outside the ${props.options.length} option(s)`);
  }
  const { width, height } = useVideoConfig();
  const stacked = height >= width;
  const square = width === height;
  const pad = Math.round(Math.min(width, height) * 0.08);
  const body = width - pad * 2;
  const tileWidth = stacked ? body : (body - 32) / 2;
  const tileHeight = stacked ? (square ? 118 : 150) : 200;
  const gap = square ? 26 : 48;
  return (
    <AbsoluteFill style={{ backgroundColor: PAPER, padding: pad, flexDirection: "column", justifyContent: "center", gap }}>
      <Animate in="fade-up" inFrames={16}>
        <Text style={{ color: S.palette.accent, fontSize: 30, fontWeight: 800, letterSpacing: 6 }}>{KICKER}</Text>
      </Animate>
      <Animate in="fade-up" inFrames={18} delay={6}>
        <Text style={{ color: INK, fontSize: stacked ? (square ? 56 : 64) : 80, fontWeight: 800, letterSpacing: -1.5 }}>{props.question}</Text>
      </Animate>
      <Timer width={body} />
      <View style={{ width: body, flexDirection: stacked ? "column" : "row", flexWrap: "wrap", gap: 32 }}>
        {props.options.map((text, index) => (
          <Tile index={index} text={text} answer={props.answer} width={tileWidth} height={tileHeight} />
        ))}
      </View>
      <Explanation width={body} text={props.explanation} />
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
  <Composition id="main" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} schema={quizSchema} component={Styled} />
));
