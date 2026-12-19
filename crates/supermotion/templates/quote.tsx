import { mount, Text, View } from "nsh";
import {
  AbsoluteFill,
  AnimatedText,
  Animate,
  Composition,
  Idle,
  Schema,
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
const DURATION = 210;

const STYLE: StyleId = "editorial-folio";
const S = stylePresets[STYLE];

const PAPER = S.palette.ground;
const INK = S.palette.ink;
const MUTED = S.palette.inkMuted;
const ACCENT = S.palette.accent;
const DISPLAY = S.typography.displayFamily;
const BODY = S.typography.bodyFamily;
const QUOTE_MARK = "\u201C";
const QUOTE = "Motion should explain the change, not decorate it.";
const AUTHOR = "Studio principle";
const ROLE = "Motion review";
const MARK_SIZE = 180;
const QUOTE_LARGEST = 104;
const QUOTE_SMALLEST = 40;
const PUSH_FROM = 1;
const PUSH_TO = 1.05;
const GLYPH_EM = 0.6;
const SPACE_EM = 0.3;
const LINE_EM = 1.2;
const STACK_GAP = 56;
const RULE_HEIGHT = 6;
const AUTHOR_HEIGHT = 38 * LINE_EM + 10 + 30 * LINE_EM;
const CHROME_HEIGHT = MARK_SIZE * LINE_EM + STACK_GAP * 3 + RULE_HEIGHT + AUTHOR_HEIGHT;

const quoteSchema = Schema.object({
  quote: Schema.string({ minLength: 1, maxLength: 160, default: QUOTE }),
  author: Schema.string({ maxLength: 60, default: AUTHOR }),
  role: Schema.string({ maxLength: 60, default: ROLE }),
});

type Props = ReturnType<typeof quoteSchema.parse>;

function wrappedHeight(text: string, size: number, width: number): number {
  let lines = 1;
  let filled = 0;
  for (const word of text.split(" ")) {
    const advance = word.length * GLYPH_EM * size;
    if (filled > 0 && filled + SPACE_EM * size + advance > width) {
      lines += 1;
      filled = advance;
    } else {
      filled = filled > 0 ? filled + SPACE_EM * size + advance : advance;
    }
  }
  return lines * size * LINE_EM;
}

function fittedSize(text: string, width: number, height: number): number {
  for (let size = QUOTE_LARGEST; size >= QUOTE_SMALLEST; size -= 1) {
    if (wrappedHeight(text, size, width) <= height) return size;
  }
  throw new Error(`quote: "${text}" does not fit ${Math.round(width)}x${Math.round(height)} px at ${QUOTE_SMALLEST} px`);
}

function Rule() {
  const frame = useCurrentFrame();
  return (
    <View
      style={{
        width: interpolate(frame(), [30, 62], [0, 180], { extrapolateLeft: "clamp", extrapolateRight: "clamp" }),
        height: RULE_HEIGHT,
        borderRadius: 3,
        backgroundColor: ACCENT,
      }}
    />
  );
}

function Video(props: Props) {
  const frame = useCurrentFrame();
  const { width, height } = useVideoConfig();
  const pad = Math.round(Math.min(width, height) * 0.1);
  const body = width - pad * 2;
  const size = fittedSize(props.quote, body, height - pad * 2 - CHROME_HEIGHT);
  const push = () =>
    interpolate(frame(), [0, DURATION], [PUSH_FROM, PUSH_TO], { extrapolateLeft: "clamp", extrapolateRight: "clamp" });
  return (
    <AbsoluteFill style={{ backgroundColor: PAPER, padding: pad, justifyContent: "center", alignItems: "center" }}>
      <View style={{ width: body, alignItems: "center", gap: STACK_GAP, transform: `scale(${push()})` }}>
        <Animate in="fade-down" inFrames={24}>
          <Idle kind="float" period={150} amount={8}>
            <Text style={{ color: ACCENT, fontFamily: DISPLAY, fontSize: MARK_SIZE, fontWeight: 600 }}>{QUOTE_MARK}</Text>
          </Idle>
        </Animate>
        <AnimatedText
          by="word"
          preset="rise"
          stagger={4}
          duration={22}
          delay={8}
          maxWidth={body}
          fontSize={size}
          fontFamily={DISPLAY}
          fontWeight={S.typography.displayWeight}
          textAlign="center"
          color={INK}
        >
          {props.quote}
        </AnimatedText>
        <Rule />
        <Animate in="fade-up" inFrames={20} delay={70}>
          <View style={{ alignItems: "center", gap: 10 }}>
            <Text style={{ color: INK, fontFamily: BODY, fontSize: 38, fontWeight: 600 }}>{props.author}</Text>
            <Text style={{ color: MUTED, fontFamily: BODY, fontSize: 30, fontWeight: 400, fontStyle: "italic" }}>{props.role}</Text>
          </View>
        </Animate>
      </View>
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
  <Composition id="main" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} schema={quoteSchema} component={Styled} />
));
