import { mount } from "nsh";
import {
  AbsoluteFill,
  AnimatedText,
  Composition,
  Schema,
  Sequence,
  Watermark,
  useVideoConfig,
  stylePresets,
  ThemeProvider,
  type StyleId,
} from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 360;

const STYLE: StyleId = "neobrutal-zine";
const S = stylePresets[STYLE];
const LINE_FRAMES = 72;

const LINES = [
  { text: "Frames wait for no one", preset: "rise", background: S.palette.accent, ink: S.palette.accentInk },
  { text: "so every number gets drawn in order", preset: "bounce", background: S.palette.ground, ink: S.palette.ink },
  { text: "one step at a time", preset: "flip", background: S.palette.ink, ink: S.palette.ground },
  { text: "and every cut lands on the beat", preset: "wave", background: S.palette.surfaceAlt, ink: S.palette.ink },
  { text: "Hold the line", preset: "scale", background: S.palette.accent, ink: S.palette.accentInk },
] as const;
const DISPLAY = S.typography.displayFamily;
const shout = (text: string) => (S.typography.displayCase === "uppercase" ? text.toUpperCase() : text);

const lyricsSchema = Schema.object({
  credit: Schema.string({ maxLength: 60, default: "Kinetic type study" }),
});

type Props = ReturnType<typeof lyricsSchema.parse>;

function Video(props: Props) {
  const { width, height } = useVideoConfig();
  const stacked = height > width;
  const size = stacked ? 92 : Math.min(128, Math.round(width * 0.11));
  const pad = Math.round(Math.min(width, height) * 0.07);
  return (
    <AbsoluteFill>
      {LINES.map((line, index) => (
        <Sequence from={index * LINE_FRAMES} durationInFrames={LINE_FRAMES}>
          <AbsoluteFill style={{ backgroundColor: line.background, justifyContent: "center", alignItems: "center", padding: pad }}>
            <AnimatedText
              by="word"
              preset={line.preset}
              stagger={4}
              duration={16}
              maxWidth={width - pad * 2}
              fontSize={size}
              fontFamily={DISPLAY}
              fontWeight={S.typography.displayWeight}
              textAlign="center"
              color={line.ink}
            >
              {shout(line.text)}
            </AnimatedText>
          </AbsoluteFill>
        </Sequence>
      ))}
      <Watermark text={props.credit} corner="bottom-right" theme={{ foreground: S.palette.inkMuted }} />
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
  <Composition id="main" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} schema={lyricsSchema} component={Styled} />
));
