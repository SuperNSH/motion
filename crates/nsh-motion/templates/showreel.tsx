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
  stylePresets,
  ThemeProvider,
  type StyleId,
} from "nsh-motion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const SCENE_FRAMES = 42;
const TRANSITION_FRAMES = 12;
const BLACK = "#070707";
const MAGENTA = "#ff2bd6";
const YELLOW = "#ffe600";
const CYAN = "#00e5ff";
const ORANGE = "#ff7a00";

type BackdropKind = "none" | "plasma" | "confetti";

type Scene = {
  word: string;
  background: string;
  ink: string;
  backdrop: BackdropKind;
  transition: TransitionType;
  direction?: TransitionDirection;
};

const SCENES: Scene[] = [
  { word: "MOTION", background: BLACK, ink: MAGENTA, backdrop: "plasma", transition: "slide", direction: "left" },
  { word: "SLIDE", background: YELLOW, ink: BLACK, backdrop: "none", transition: "wipe", direction: "right" },
  { word: "WIPE", background: CYAN, ink: BLACK, backdrop: "none", transition: "iris" },
  { word: "IRIS", background: ORANGE, ink: BLACK, backdrop: "confetti", transition: "blinds", direction: "left" },
  { word: "BLINDS", background: BLACK, ink: CYAN, backdrop: "none", transition: "glitch" },
  { word: "GLITCH", background: MAGENTA, ink: BLACK, backdrop: "none", transition: "dissolve" },
  { word: "DISSOLVE", background: YELLOW, ink: MAGENTA, backdrop: "none", transition: "ripple" },
  { word: "RIPPLE", background: BLACK, ink: YELLOW, backdrop: "confetti", transition: "swirl" },
  { word: "SWIRL", background: CYAN, ink: MAGENTA, backdrop: "none", transition: "burn" },
  { word: "BURN", background: ORANGE, ink: BLACK, backdrop: "plasma", transition: "pixelate" },
  { word: "PIXELATE", background: BLACK, ink: ORANGE, backdrop: "none", transition: "cube", direction: "right" },
  { word: "CUBE", background: MAGENTA, ink: YELLOW, backdrop: "none", transition: "flip", direction: "left" },
  { word: "FLIP", background: YELLOW, ink: BLACK, backdrop: "confetti", transition: "clock-wipe", direction: "top" },
  { word: "CLOCK", background: CYAN, ink: BLACK, backdrop: "none", transition: "barn-door", direction: "left" },
  { word: "MAKE IT MOVE", background: BLACK, ink: YELLOW, backdrop: "none", transition: "circle-reveal", direction: "bottom-right" },
];

const DURATION = 462;

const STYLE: StyleId = "neobrutal-zine";
const S = stylePresets[STYLE];

const showreelSchema = Schema.object({
  signature: Schema.string({ maxLength: 40, default: "nsh-motion" }),
});

type Props = ReturnType<typeof showreelSchema.parse>;

function SceneBackdrop(props: { kind: BackdropKind; ink: string; background: string }) {
  if (props.kind === "plasma") return <Plasma colors={[props.ink, props.background]} speed={0.6} />;
  if (props.kind === "confetti") return <Confetti colors={[props.ink, "#ffffff"]} count={70} />;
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
        <Text style={{ color: scene.ink, fontSize: size, fontWeight: 900, letterSpacing: -6 }}>{scene.word}</Text>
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
  return <AbsoluteFill style={{ backgroundColor: BLACK }}>{transitionSeries(items)}</AbsoluteFill>;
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
