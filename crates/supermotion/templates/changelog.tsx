import { mount, Text, View } from "nsh";
import {
  AbsoluteFill,
  Animate,
  CallToAction,
  Composition,
  ProgressBar,
  Schema,
  useVideoConfig,
  contrastRatio,
  readableInk,
  stylePresets,
  ThemeProvider,
  type StyleId,
} from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 420;

const STYLE: StyleId = "drafting-vellum";
const S = stylePresets[STYLE];

const PAPER = S.palette.ground;
const INK = S.palette.ink;
const MUTED = S.palette.inkMuted;
const ACCENT = S.palette.accent;
const KICKER_COLOR = contrastRatio(ACCENT, PAPER) >= 4.5 ? ACCENT : INK;
const KIND_COLORS: Record<string, string> = { Added: S.palette.status.positive, Fixed: S.palette.status.negative, Improved: S.palette.status.info };
const KICKER = "RELEASE NOTES";
const CTA = "Full notes in CHANGELOG.md";
const ROW_START = 72;
const ROW_FRAMES = 52;
const VERSION_EM = 0.6;
const DEFAULT_CHANGES = [
  "Added: Twenty starter templates for init",
  "Improved: Captions keep their size on portrait frames",
  "Fixed: Lower thirds no longer clip on square frames",
  "Fixed: Check reports tiny text inside tickers",
];

const changelogSchema = Schema.object({
  version: Schema.string({ maxLength: 16, default: "2.4.0" }),
  date: Schema.string({ maxLength: 40, default: "December 2026" }),
  changes: Schema.array(Schema.string({ maxLength: 60 }), { maxItems: 5, default: DEFAULT_CHANGES }),
});

type Props = ReturnType<typeof changelogSchema.parse>;

function splitChange(change: string): { kind: string; text: string } {
  const at = change.indexOf(": ");
  if (at < 0) throw new Error(`changelog: a change needs a "Kind: text" form, got "${change}"`);
  return { kind: change.slice(0, at), text: change.slice(at + 2) };
}

function Change(props: { change: string; index: number; column: boolean; size: number }) {
  const { kind, text } = splitChange(props.change);
  const color = KIND_COLORS[kind] ?? ACCENT;
  return (
    <Animate in="fade-up" inFrames={16} delay={ROW_START + props.index * ROW_FRAMES}>
      <View style={{ flexDirection: props.column ? "column" : "row", alignItems: props.column ? "flex-start" : "center", gap: props.column ? 12 : 32 }}>
        <View style={{ width: props.column ? 200 : 230, paddingTop: 10, paddingBottom: 10, borderRadius: 26, backgroundColor: color, alignItems: "center" }}>
          <Text style={{ color: readableInk(color, STYLE), fontSize: 28, fontWeight: 800, letterSpacing: 1 }}>{kind.toUpperCase()}</Text>
        </View>
        <View style={{ flexShrink: 1 }}>
          <Text style={{ color: INK, fontSize: props.size, fontWeight: 600 }}>{text}</Text>
        </View>
      </View>
    </Animate>
  );
}

function Video(props: Props) {
  const { width, height } = useVideoConfig();
  const stacked = height >= width;
  const portrait = height > width;
  const pad = Math.round(Math.min(width, height) * 0.08);
  const square = width === height;
  const changeSize = portrait ? 40 : square ? 36 : 42;
  const versionSize = Math.min(portrait ? 210 : stacked ? 150 : 170, Math.floor((width - pad * 2) / (`v${props.version}`.length * VERSION_EM)));
  const end = ROW_START + props.changes.length * ROW_FRAMES;
  return (
    <AbsoluteFill style={{ backgroundColor: PAPER, padding: pad, flexDirection: "column", justifyContent: "center", gap: 56 }}>
      <Animate in="fade-up" inFrames={18}>
        <View style={{ gap: 14 }}>
          <Text style={{ color: KICKER_COLOR, fontSize: 28, fontWeight: 800, letterSpacing: 6 }}>{KICKER}</Text>
          <View style={{ flexDirection: portrait ? "column" : "row", alignItems: portrait ? "flex-start" : "flex-end", gap: portrait ? 4 : 28 }}>
            <Text style={{ color: INK, fontSize: versionSize, fontWeight: 800, letterSpacing: -4 }}>{`v${props.version}`}</Text>
            <Text style={{ color: MUTED, fontSize: portrait ? 40 : 34, fontWeight: 600, paddingBottom: portrait ? 0 : 30 }}>{props.date}</Text>
          </View>
        </View>
      </Animate>
      <View style={{ gap: stacked ? 36 : 30 }}>
        {props.changes.map((change, index) => (
          <Change change={change} index={index} column={portrait} size={changeSize} />
        ))}
      </View>
      <Animate in="fade-up" inFrames={18} delay={end}>
        <CallToAction label={CTA} theme={{ accent: ACCENT, background: S.palette.accentInk }} />
      </Animate>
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
  <Composition id="main" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} schema={changelogSchema} component={Styled} />
));
