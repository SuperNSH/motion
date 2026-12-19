import { mount, Text } from "nsh";
import {
  AbsoluteFill,
  Animate,
  Composition,
  Confetti,
  Plasma,
  Schema,
  useVideoConfig,
  transitionSeries,
  type TransitionItem,
  type TransitionType,
  type TransitionDirection,
  contrastRatio,
  readableInk,
  stylePresets,
  ThemeProvider,
  type StyleId,
} from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const SCENE_FRAMES = 42;
const TRANSITION_FRAMES = 12;

type BackdropKind = "none" | "plasma" | "confetti";

type Scene = {
  word: string;
  background: string;
  ink: string;
  backdrop: BackdropKind;
  transition: TransitionType;
  direction?: TransitionDirection;
};

const STYLE: StyleId = "neobrutal-zine";
const S = stylePresets[STYLE];
const [DARK, LIGHT] = [S.palette.ink, S.palette.ground].sort((a, b) => contrastRatio(a, "#000000") - contrastRatio(b, "#000000"));
const ACCENT = S.palette.accent;
const [TONE_A, TONE_B, TONE_C] = S.palette.series.slice(1, 4);

function inkOn(background: string, wanted: string): string {
  return contrastRatio(wanted, background) >= 4.5 ? wanted : readableInk(background, STYLE);
}

const SCENES: Scene[] = [
  { word: "MOTION", background: DARK, ink: inkOn(DARK, ACCENT), backdrop: "plasma", transition: "slide", direction: "left" },
  { word: "SLIDE", background: TONE_A, ink: inkOn(TONE_A, DARK), backdrop: "none", transition: "wipe", direction: "right" },
  { word: "WIPE", background: TONE_B, ink: inkOn(TONE_B, DARK), backdrop: "none", transition: "iris" },
  { word: "IRIS", background: TONE_C, ink: inkOn(TONE_C, DARK), backdrop: "confetti", transition: "blinds", direction: "left" },
  { word: "BLINDS", background: DARK, ink: inkOn(DARK, TONE_B), backdrop: "none", transition: "glitch" },
  { word: "GLITCH", background: ACCENT, ink: inkOn(ACCENT, DARK), backdrop: "none", transition: "dissolve" },
  { word: "DISSOLVE", background: TONE_A, ink: inkOn(TONE_A, ACCENT), backdrop: "none", transition: "ripple" },
  { word: "RIPPLE", background: DARK, ink: inkOn(DARK, TONE_A), backdrop: "confetti", transition: "swirl" },
  { word: "SWIRL", background: TONE_B, ink: inkOn(TONE_B, ACCENT), backdrop: "none", transition: "burn" },
  { word: "BURN", background: TONE_C, ink: inkOn(TONE_C, DARK), backdrop: "plasma", transition: "pixelate" },
  { word: "PIXELATE", background: DARK, ink: inkOn(DARK, TONE_C), backdrop: "none", transition: "cube", direction: "right" },
  { word: "CUBE", background: ACCENT, ink: inkOn(ACCENT, TONE_A), backdrop: "none", transition: "flip", direction: "left" },
  { word: "FLIP", background: TONE_A, ink: inkOn(TONE_A, DARK), backdrop: "confetti", transition: "clock-wipe", direction: "top" },
  { word: "CLOCK", background: TONE_B, ink: inkOn(TONE_B, DARK), backdrop: "none", transition: "barn-door", direction: "left" },
  { word: "MAKE IT MOVE", background: DARK, ink: inkOn(DARK, TONE_A), backdrop: "none", transition: "circle-reveal", direction: "bottom-right" },
];

const DURATION = 462;

const showreelSchema = Schema.object({
  signature: Schema.string({ maxLength: 40, default: "supermotion" }),
});

type Props = ReturnType<typeof showreelSchema.parse>;

function SceneBackdrop(props: { kind: BackdropKind; ink: string; background: string }) {
  if (props.kind === "plasma") return <Plasma colors={[props.ink, props.background]} speed={0.6} />;
  if (props.kind === "confetti") return <Confetti colors={[props.ink, LIGHT]} count={70} />;
  return null;
}

function SceneView(props: { scene: Scene; index: number; signature: string }) {
  const { scene } = props;
  const { width } = useVideoConfig();
  const last = props.index === SCENES.length - 1;
  const size = Math.min(230, (width * 0.86) / (scene.word.length * 0.62));
  return (
    <AbsoluteFill style={{ backgroundColor: scene.background, justifyContent: "center", alignItems: "center", gap: 40 }}>
      <SceneBackdrop kind={scene.backdrop} ink={scene.ink} background={scene.background} />
      <Animate in="pop" inFrames={12}>
        <Text style={{ color: scene.ink, fontFamily: S.typography.displayFamily, fontSize: size, fontWeight: S.typography.displayWeight, letterSpacing: -6 }}>{scene.word}</Text>
      </Animate>
      {last ? <Text style={{ color: scene.ink, fontSize: 48, fontWeight: 800, letterSpacing: 4, width: width * 0.86, textAlign: "center" }}>{props.signature}</Text> : null}
    </AbsoluteFill>
  );
}

function Video(props: Props) {
  const items: TransitionItem[] = SCENES.map((scene, index) => ({
    durationInFrames: SCENE_FRAMES,
    component: () => <SceneView scene={scene} index={index} signature={props.signature} />,
    transition:
      index === 0
        ? undefined
        : { type: scene.transition, direction: scene.direction, durationInFrames: TRANSITION_FRAMES },
  }));
  return <AbsoluteFill style={{ backgroundColor: DARK }}>{transitionSeries(items)}</AbsoluteFill>;
}

function Styled(props: Props) {
  return (
    <ThemeProvider theme={STYLE}>
      <Video {...props} />
    </ThemeProvider>
  );
}

mount(() => (
  <Composition id="main" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} schema={showreelSchema} component={Styled} />
));
