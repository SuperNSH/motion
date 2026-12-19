import { mount, Text, View } from "nsh";
import {
  AbsoluteFill,
  Animate,
  CodeMorph,
  CodeWindow,
  Composition,
  Schema,
  Sequence,
  Terminal,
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
const DURATION = 480;

const STYLE: StyleId = "drafting-vellum";
const S = stylePresets[STYLE];

const BACKGROUND = S.palette.ground;
const INK = S.palette.ink;
const ACCENT = S.palette.accent;
const DISPLAY = S.typography.displayFamily;
const THEME = "dracula";
const FILE = "render.tsx";
const EYEBROW = "WALKTHROUGH";
const TITLE = "Render one frame, step by step";
const STEPS = [
  `function render(frame: number) {
  return paint(frame);
}`,
  `function render(frame: number) {
  const pixels = paint(frame);
  return encode(pixels);
}`,
  `export function render(frame: number) {
  const pixels = paint(frame);
  return encode(pixels, { codec: "h264" });
}`,
];
const TERMINAL = [
  { command: "supermotion render video.tsx -o out.mp4", output: ["rendering 540 frames at 1920x1080", "wrote out.mp4"] },
  { command: "supermotion check video.tsx", output: ["0 findings"] },
];
const OUTRO = "Every frame is a function of its number.";
const MORPH_START = 75;
const TERMINAL_START = 255;
const OUTRO_START = 400;
const OUTRO_PUSH_TO = 1.03;

const codeSchema = Schema.object({
  title: Schema.string({ maxLength: 60, default: TITLE }),
});

type Props = ReturnType<typeof codeSchema.parse>;

function Morph(props: { width: number; fontSize: number }) {
  const frame = useCurrentFrame();
  const at = () => interpolate(frame(), [30, 60, 90, 120], [0, 1, 1, 2], { extrapolateLeft: "clamp", extrapolateRight: "clamp" });
  return (
    <CodeWindow title={FILE} theme={THEME} style={{ width: props.width }}>
      <CodeMorph steps={STEPS} at={at()} lang="tsx" theme={THEME} fontSize={props.fontSize} />
    </CodeWindow>
  );
}

function Outro(props: { frames: number; size: number; pad: number }) {
  const frame = useCurrentFrame();
  const push = () => interpolate(frame(), [0, props.frames], [1, OUTRO_PUSH_TO], { extrapolateLeft: "clamp", extrapolateRight: "clamp" });
  return (
    <AbsoluteFill style={{ justifyContent: "center", alignItems: "center", padding: props.pad }}>
      <View style={{ transform: `scale(${push()})` }}>
        <Animate in="fade-up" inFrames={18}>
          <Text style={{ color: INK, fontFamily: DISPLAY, fontSize: props.size, fontWeight: S.typography.displayWeight, letterSpacing: -1.5, textAlign: "center" }}>{OUTRO}</Text>
        </Animate>
      </View>
    </AbsoluteFill>
  );
}

function Video(props: Props) {
  const { width, height } = useVideoConfig();
  const stacked = height > width;
  const square = width === height;
  const pad = Math.round(Math.min(width, height) * 0.08);
  const codeWidth = stacked || square ? width - pad * 2 : Math.round(width * 0.7);
  const codeSize = stacked || square ? 30 : 36;
  const terminalSize = stacked || square ? 34 : 40;
  const outroSize = stacked || square ? 60 : 72;
  return (
    <AbsoluteFill style={{ backgroundColor: BACKGROUND, padding: pad, flexDirection: "column", justifyContent: "center", gap: 48 }}>
      <Sequence from={0} durationInFrames={MORPH_START}>
        <AbsoluteFill style={{ justifyContent: "center", alignItems: "center", padding: pad }}>
          <Animate out="fade" outFrames={12}>
            <Animate in="fade-up" inFrames={18}>
              <View style={{ gap: 14 }}>
                <Text style={{ color: ACCENT, fontFamily: S.typography.monoFamily, fontSize: 28, fontWeight: 500, letterSpacing: 6 }}>{EYEBROW}</Text>
                <Text style={{ color: INK, fontFamily: DISPLAY, fontSize: stacked ? 60 : 72, fontWeight: S.typography.displayWeight, letterSpacing: -1.5 }}>{props.title}</Text>
              </View>
            </Animate>
          </Animate>
        </AbsoluteFill>
      </Sequence>
      <Sequence from={MORPH_START} durationInFrames={TERMINAL_START - MORPH_START}>
        <AbsoluteFill style={{ justifyContent: "center", alignItems: "center", padding: pad }}>
          <Animate out="fade" outFrames={12}>
            <Morph width={codeWidth} fontSize={codeSize} />
          </Animate>
        </AbsoluteFill>
      </Sequence>
      <Sequence from={TERMINAL_START} durationInFrames={OUTRO_START - TERMINAL_START}>
        <AbsoluteFill style={{ justifyContent: "center", alignItems: "center", padding: pad }}>
          <Animate out="fade" outFrames={12}>
            <Terminal lines={TERMINAL} theme="nord" fontSize={terminalSize} style={{ width: codeWidth }} />
          </Animate>
        </AbsoluteFill>
      </Sequence>
      <Sequence from={OUTRO_START} durationInFrames={DURATION - OUTRO_START}>
        <Outro frames={DURATION - OUTRO_START} size={outroSize} pad={pad} />
      </Sequence>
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
  <Composition id="main" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} schema={codeSchema} component={Styled} />
));
