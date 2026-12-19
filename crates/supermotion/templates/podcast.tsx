import { mount, Text, View } from "nsh";
import {
  AbsoluteFill,
  Animate,
  Audio,
  Captions,
  Composition,
  ProgressBar,
  Schema,
  Spectrum,
  noise2D,
  useCurrentFrame,
  useVideoConfig,
  type CaptionWord,
  stylePresets,
  ThemeProvider,
  type StyleId,
} from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 480;

const STYLE: StyleId = "atelier-bloom";
const S = stylePresets[STYLE];

const BACKGROUND = S.palette.ground;
const INK = S.palette.ink;
const MUTED = S.palette.inkMuted;
const ACCENT = S.palette.accent;
const SCRIPT =
  "Most video tools need a browser to draw a frame. This one does not. Every frame is a pure function of its number, so a render repeats exactly, on any machine, at any painter count.";
const FIRST_WORD_MS = 600;
const WORD_MS = 360;
const BAR_COUNT = 56;

const episodeSchema = Schema.object({
  show: Schema.string({ maxLength: 40, default: "THE NATIVE HOUR" }),
  episode: Schema.string({ maxLength: 90, default: "Rendering video from TSX, no browser" }),
  host: Schema.string({ maxLength: 40, default: "Ada Lovelace" }),
  src: Schema.string({ default: "" }),
});

type Props = ReturnType<typeof episodeSchema.parse>;

const WORDS: CaptionWord[] = SCRIPT.split(" ").map((text, index) => ({
  text,
  startMs: FIRST_WORD_MS + index * WORD_MS,
  endMs: FIRST_WORD_MS + (index + 1) * WORD_MS,
}));

function level(index: number, frame: number): number {
  const wave = (noise2D(index * 0.32, frame * 0.07, 11) + 1) / 2;
  return 0.12 + 0.88 * Math.min(1, Math.max(0, wave));
}

function ProceduralBars(props: { width: number; height: number }) {
  const frame = useCurrentFrame();
  return (
    <View style={{ width: props.width, height: props.height, flexDirection: "row", alignItems: "center", justifyContent: "space-between" }}>
      {Array.from({ length: BAR_COUNT }, (_, index) => (
        <View
          style={{
            width: (props.width / BAR_COUNT) * 0.56,
            height: props.height * level(index, frame()),
            borderRadius: 99,
            backgroundColor: ACCENT,
          }}
        />
      ))}
    </View>
  );
}

function Audiogram(props: { src: string; width: number; height: number }) {
  if (props.src === "") return <ProceduralBars width={props.width} height={props.height} />;
  return (
    <Spectrum src={props.src} bands={BAR_COUNT} kind="mirror" color={ACCENT} style={{ width: props.width, height: props.height }} />
  );
}

function Header(props: Props) {
  const { width, height } = useVideoConfig();
  const titleSize = height > width ? 76 : 88;
  return (
    <View style={{ gap: 18 }}>
      <Animate in="fade-up" inFrames={18}>
        <Text style={{ color: ACCENT, fontSize: 30, fontWeight: 700, letterSpacing: 6 }}>{props.show}</Text>
      </Animate>
      <Animate in="fade-up" inFrames={22} delay={6}>
        <Text style={{ color: INK, fontFamily: S.typography.displayFamily, fontSize: titleSize, fontWeight: S.typography.displayWeight, letterSpacing: -1.5 }}>
          {props.episode}
        </Text>
      </Animate>
      <Animate in="fade-up" inFrames={18} delay={14}>
        <Text style={{ color: MUTED, fontSize: 34, fontWeight: 500 }}>{`with ${props.host}`}</Text>
      </Animate>
    </View>
  );
}

function Video(props: Props) {
  const { width, height } = useVideoConfig();
  const pad = Math.round(Math.min(width, height) * 0.09);
  const bodyWidth = width - pad * 2;
  const audiogramHeight = Math.round(height * 0.3);
  const captionsHeight = Math.round(height * 0.2);
  return (
    <AbsoluteFill style={{ backgroundColor: BACKGROUND, padding: pad, flexDirection: "column", justifyContent: "space-between" }}>
      <Header show={props.show} episode={props.episode} host={props.host} src={props.src} />
      <View style={{ width: bodyWidth, height: audiogramHeight, alignItems: "center", justifyContent: "center" }}>
        <Audiogram src={props.src} width={bodyWidth} height={audiogramHeight} />
      </View>
      <View style={{ width: bodyWidth, height: captionsHeight, justifyContent: "center" }}>
        <Captions words={WORDS} mode="karaoke" placement="center" maxLines={2} />
      </View>
      {props.src === "" ? null : <Audio src={props.src} />}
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
  <Composition id="main" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} schema={episodeSchema} component={Styled} />
));
