import { mount, Text, View } from "nsh";
import {
  AbsoluteFill,
  Animate,
  CallToAction,
  Composition,
  ProgressBar,
  Schema,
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
const DURATION = 540;

const STYLE: StyleId = "risograph-cobalt";
const S = stylePresets[STYLE];

const PAPER = S.palette.ground;
const INK = S.palette.ink;
const ACCENT = S.palette.accent;
const TRACK = S.palette.surfaceAlt;
const DISPLAY = S.typography.displayFamily;
const KICKER = "TOP 5";
const TITLE = "Five habits for faster video edits";
const ITEMS = [
  "Cut on the beat, not the frame",
  "Keep one idea in each scene",
  "Let text land before it is read",
  "Reuse one timing curve everywhere",
  "End on a clear next step",
];
const CTA = "Save this list";
const FIRST_ROW = 96;
const ROW_FRAMES = 78;
const ROW_FILL = 62;
const ROW_NUMBER_WIDTH = 110;
const ROW_NUMBER_GAP = 36;
const ROW_TEXT_GAP = 14;
const ROW_BAR = 6;
const GLYPH_EM = 0.6;
const SPACE_EM = 0.3;
const LINE_EM = 1.2;
const KICKER_HEIGHT = 32 * LINE_EM;
const CTA_HEIGHT = 96;
const HEADER_GAP = 28;
const STACK_GAP = 56;
const TITLE_SMALLEST = 40;

const listicleSchema = Schema.object({
  title: Schema.string({ minLength: 1, maxLength: 80, default: TITLE }),
  items: Schema.array(Schema.string({ maxLength: 60 }), { minItems: 1, maxItems: 5, default: ITEMS }),
});

type Props = ReturnType<typeof listicleSchema.parse>;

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

function fittedSize(text: string, width: number, height: number, largest: number): number {
  for (let size = largest; size >= TITLE_SMALLEST; size -= 1) {
    if (wrappedHeight(text, size, width) <= height) return size;
  }
  throw new Error(`listicle: title "${text}" does not fit ${Math.round(width)}x${Math.round(height)} px at ${TITLE_SMALLEST} px`);
}

function Row(props: { index: number; text: string; width: number; stacked: boolean }) {
  const frame = useCurrentFrame();
  const start = FIRST_ROW + props.index * ROW_FRAMES;
  const fill = () =>
    interpolate(frame(), [start, start + ROW_FILL], [0, props.width], {
      extrapolateLeft: "clamp",
      extrapolateRight: "clamp",
    });
  return (
    <Animate in="fade-right" inFrames={18} delay={start - 10}>
      <View style={{ flexDirection: "row", alignItems: "center", gap: ROW_NUMBER_GAP }}>
        <Text style={{ color: ACCENT, fontFamily: DISPLAY, fontSize: 56, fontWeight: S.typography.displayWeight, width: ROW_NUMBER_WIDTH }}>
          {String(props.index + 1).padStart(2, "0")}
        </Text>
        <View style={{ gap: ROW_TEXT_GAP, width: props.width }}>
          <Text style={{ color: INK, fontFamily: S.typography.bodyFamily, fontSize: props.stacked ? 40 : 50, fontWeight: 700 }}>{props.text}</Text>
          <View style={{ width: props.width, height: ROW_BAR, borderRadius: 3, backgroundColor: TRACK }}>
            <View style={{ width: fill(), height: ROW_BAR, borderRadius: 3, backgroundColor: ACCENT }} />
          </View>
        </View>
      </View>
    </Animate>
  );
}

function Video(props: Props) {
  const { width, height } = useVideoConfig();
  const stacked = height >= width;
  const square = width === height;
  const pad = Math.round(Math.min(width, height) * 0.08);
  const rowGap = square ? 18 : 40;
  const rowTextSize = stacked ? 40 : 50;
  const rowHeight = rowTextSize * LINE_EM + ROW_TEXT_GAP + ROW_BAR;
  const listHeight = props.items.length * rowHeight + (props.items.length - 1) * rowGap;
  const headerWidth = stacked ? width - pad * 2 : width * 0.34;
  const listWidth = stacked
    ? width - pad * 2 - ROW_NUMBER_WIDTH - ROW_NUMBER_GAP
    : Math.min(width - pad * 3 - headerWidth - ROW_NUMBER_WIDTH - ROW_NUMBER_GAP, 920);
  const chromeHeight = stacked
    ? KICKER_HEIGHT + HEADER_GAP + listHeight + CTA_HEIGHT + STACK_GAP * 2
    : KICKER_HEIGHT + HEADER_GAP * 2 + CTA_HEIGHT;
  const titleSize = fittedSize(props.title, headerWidth, height - pad * 2 - chromeHeight, stacked ? (square ? 72 : 84) : 96);
  const rowsEnd = FIRST_ROW + props.items.length * ROW_FRAMES;
  const callToAction = () => (
    <Animate in="fade-up" inFrames={18} delay={rowsEnd - 20}>
      <CallToAction label={CTA} theme={{ accent: ACCENT, background: S.palette.accentInk }} />
    </Animate>
  );
  return (
    <AbsoluteFill style={{ backgroundColor: PAPER, padding: pad, flexDirection: stacked ? "column" : "row", gap: stacked ? STACK_GAP : pad, alignItems: stacked ? "flex-start" : "center", justifyContent: stacked ? "center" : "flex-start" }}>
      <View style={{ flexShrink: 0, width: headerWidth, gap: HEADER_GAP, justifyContent: "center" }}>
        <Animate in="fade-up" inFrames={18}>
          <Text style={{ color: ACCENT, fontFamily: DISPLAY, fontSize: 32, fontWeight: S.typography.displayWeight, letterSpacing: 6 }}>{KICKER}</Text>
        </Animate>
        <Animate in="fade-up" inFrames={22} delay={8}>
          <Text style={{ color: INK, fontFamily: DISPLAY, fontSize: titleSize, fontWeight: S.typography.displayWeight, letterSpacing: -2 }}>{props.title}</Text>
        </Animate>
        {stacked ? null : callToAction()}
      </View>
      <View style={{ gap: rowGap, flexShrink: 0 }}>
        {props.items.map((text, index) => (
          <Row index={index} text={text} width={listWidth} stacked={stacked} />
        ))}
      </View>
      {stacked ? callToAction() : null}
      <ProgressBar position="bottom" height={6} color={ACCENT} />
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
  <Composition id="main" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} schema={listicleSchema} component={Styled} />
));
