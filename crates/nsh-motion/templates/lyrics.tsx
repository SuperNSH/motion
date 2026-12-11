import { mount } from "nsh";
import {
  AbsoluteFill,
  AnimatedText,
  Composition,
  Schema,
  Sequence,
  Watermark,
  useVideoConfig,
} from "nsh-motion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 360;
const LINE_FRAMES = 72;

const LINES = [
  { text: "Frames wait for no one", preset: "rise", background: "#ff3d2e", ink: "#fff7ed" },
  { text: "so every number gets drawn in order", preset: "bounce", background: "#ffd60a", ink: "#111111" },
  { text: "one step at a time", preset: "flip", background: "#111111", ink: "#ffd60a" },
  { text: "and every cut lands on the beat", preset: "wave", background: "#2ec4b6", ink: "#0a0a0a" },
  { text: "Hold the line", preset: "scale", background: "#ff3d2e", ink: "#fff7ed" },
] as const;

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
              fontWeight={800}
              textAlign="center"
              color={line.ink}
            >
              {line.text}
            </AnimatedText>
          </AbsoluteFill>
        </Sequence>
      ))}
      <Watermark text={props.credit} corner="bottom-right" theme={{ foreground: "#111111" }} />
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="main" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} schema={lyricsSchema} component={Video} />
));
