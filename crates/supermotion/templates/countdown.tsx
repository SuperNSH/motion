import { mount, Text, View } from "nsh";
import {
  AbsoluteFill,
  Animate,
  Composition,
  Countdown,
  ProgressBar,
  Schema,
  Starfield,
  Watermark,
  useVideoConfig,
  stylePresets,
  ThemeProvider,
  type StyleId,
} from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 240;

const STYLE: StyleId = "kinetic-broadcast";
const S = stylePresets[STYLE];

const BACKGROUND = S.palette.ground;
const INK = S.palette.ink;
const MUTED = S.palette.inkMuted;
const SIGNAL = S.palette.accent;
const COUNT_LABEL = "Going live in";
const DONE_LABEL = "Live now";
const EYEBROW = "LAUNCH DAY";
const EYEBROW_SIZE = 30;
const WHEN_SIZE = 36;
const RING_SCALE = 0.46;
const TITLE_LARGEST = 96;
const TITLE_SMALLEST = 40;
const GLYPH_EM = 0.6;
const SPACE_EM = 0.3;
const LINE_EM = 1.2;
const STACK_GAP = 56;
const TITLE_GAP = 14;

const countdownSchema = Schema.object({
  event: Schema.string({ maxLength: 60, default: "supermotion 1.0 release" }),
  when: Schema.string({ maxLength: 40, default: "Thursday 18:00 UTC" }),
  seconds: Schema.number({ min: 1, max: 5, integer: true, default: 5 }),
});

type Props = ReturnType<typeof countdownSchema.parse>;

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
  for (let size = TITLE_LARGEST; size >= TITLE_SMALLEST; size -= 1) {
    if (wrappedHeight(text, size, width) <= height) return size;
  }
  throw new Error(`countdown: event "${text}" does not fit ${Math.round(width)}x${Math.round(height)} px at ${TITLE_SMALLEST} px`);
}

function Video(props: Props) {
  const { width, height } = useVideoConfig();
  const pad = Math.round(Math.min(width, height) * 0.06);
  const ring = Math.round(Math.min(width, height) * RING_SCALE);
  const textWidth = width - pad * 2;
  const titleHeight = height - pad * 2 - ring - EYEBROW_SIZE * LINE_EM - WHEN_SIZE * LINE_EM - TITLE_GAP - STACK_GAP * 2;
  const titleSize = fittedSize(props.event, textWidth, titleHeight);
  return (
    <AbsoluteFill style={{ backgroundColor: BACKGROUND, padding: pad, justifyContent: "center", alignItems: "center", gap: STACK_GAP }}>
      <Starfield colors={[INK, SIGNAL]} density={0.5} background={BACKGROUND} seed={7} />
      <Animate in="fade-up" inFrames={18}>
        <Text style={{ color: SIGNAL, fontSize: EYEBROW_SIZE, fontWeight: 700, letterSpacing: 8 }}>{EYEBROW}</Text>
      </Animate>
      <Countdown
        seconds={props.seconds}
        label={COUNT_LABEL}
        doneLabel={DONE_LABEL}
        theme={{ accent: SIGNAL }}
        durationInFrames={DURATION}
        style={{ width: ring, height: ring }}
      />
      <Animate in="fade-up" inFrames={20} delay={10} style={{ alignItems: "center", gap: TITLE_GAP }}>
        <View style={{ alignItems: "center", gap: TITLE_GAP, width: textWidth }}>
          <Text style={{ color: INK, fontSize: titleSize, fontWeight: 700, letterSpacing: -2, textAlign: "center", width: textWidth }}>
            {props.event}
          </Text>
          <Text style={{ color: MUTED, fontSize: WHEN_SIZE, fontWeight: 500, textAlign: "center", width: textWidth }}>{props.when}</Text>
        </View>
      </Animate>
      <ProgressBar position="bottom" height={8} color={SIGNAL} />
      <Watermark text="supermotion.fyi" corner="top-right" />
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
  <Composition id="main" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} schema={countdownSchema} component={Styled} />
));
