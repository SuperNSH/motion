import { mount, View } from "nsh";
import {
  AbsoluteFill,
  AnimatedText,
  Arrow,
  BeatPulse,
  Captions,
  Circle,
  ClipTo,
  Composition,
  Counter,
  CountFlip,
  FitText,
  GradientText,
  HighlightText,
  LightRays,
  Line,
  Marker,
  Morph,
  NumberWheel,
  OutlineText,
  Parallax,
  RollingText,
  RoughUnderline,
  Scramble,
  Snow,
  Sparks,
  Spectrum,
  TextPath,
  Typewriter,
  UnderlineText,
  useCurrentFrame,
  VolumeMeter,
  Waveform,
  ZoomTo,
} from "supermotion";

type Props = { kind: string; live: boolean; at: number; src: string };

const RED = "#ff0000";
const GREEN = "#00ff00";
const BLUE = "#0000ff";
const WHITE = "#ffffff";

const WORDS = [
  { text: "ONE", startMs: 0, endMs: 1000 },
  { text: "TWO", startMs: 1000, endMs: 2000 },
];

const OTHER = [
  { text: "THREE", startMs: 0, endMs: 1000 },
  { text: "FOUR", startMs: 1000, endMs: 2000 },
];

const GAPPED = [
  { text: "ONE", startMs: 0, endMs: 500 },
  { text: "TWO", startMs: 1500, endMs: 2000 },
];

const LONG = ["WONDERFUL", "SPECTACULAR", "MAGNIFICENT", "EXTRAORDINARY", "REMARKABLE", "TREMENDOUS"].map((text, index) => ({
  text,
  startMs: index * 100,
  endMs: index * 100 + 100,
}));

function Quadrants() {
  return (
    <View style={{ width: 320, height: 180, flexDirection: "row", flexWrap: "wrap" }}>
      <View style={{ width: 160, height: 90, backgroundColor: RED }} />
      <View style={{ width: 160, height: 90, backgroundColor: GREEN }} />
      <View style={{ width: 160, height: 90, backgroundColor: BLUE }} />
      <View style={{ width: 160, height: 90, backgroundColor: WHITE }} />
    </View>
  );
}

function Case(props: Props) {
  const frame = useCurrentFrame();
  function pick<T>(before: T, after: T): T {
    return props.live && frame() < props.at ? before : after;
  }
  if (props.kind === "circle") return <Circle cx={160} cy={90} radius={60} fill={pick(RED, GREEN)} />;
  if (props.kind === "line") return <Line from={[40, 90]} to={[280, 90]} stroke={pick(RED, BLUE)} strokeWidth={pick(4, 30)} cap={pick<"butt" | "round">("butt", "round")} />;
  if (props.kind === "arrow") return <Arrow from={[40, 150]} to={[280, 30]} stroke={RED} strokeWidth={8} dash={pick<number[]>([], [14, 10])} join={pick<"round" | "miter">("round", "miter")} />;
  if (props.kind === "morph") return <Morph from="M 40 90 L 280 90" to="M 40 40 L 280 140" progress={0.5} stroke={pick(RED, GREEN)} strokeWidth={10} />;
  if (props.kind === "rough") return <RoughUnderline x={pick(20, 60)} y={pick(60, 120)} width={pick(80, 200)} roughness={pick(0, 6)} stroke={RED} strokeWidth={8} />;
  if (props.kind === "counter") return <Counter from={pick(0, 500)} to={pick(10, 9000)} durationInFrames={1} color={pick(WHITE, GREEN)} fontSize={48} />;
  if (props.kind === "animated") return <AnimatedText color={pick(WHITE, GREEN)} fontSize={40} duration={1}>Hello world</AnimatedText>;
  if (props.kind === "gradient") return <GradientText colors={pick([RED, BLUE], [GREEN, WHITE])} fontSize={48}>Hello</GradientText>;
  if (props.kind === "outline") return <OutlineText color={pick(WHITE, GREEN)} strokeColor={pick(BLUE, RED)} fontSize={48}>Hello</OutlineText>;
  if (props.kind === "highlight") return <HighlightText highlight={pick(RED, GREEN)} duration={1} fontSize={40}>Hello world</HighlightText>;
  if (props.kind === "underline") return <UnderlineText lineColor={pick(RED, GREEN)} duration={1} fontSize={40}>Hello world</UnderlineText>;
  if (props.kind === "typewriter") return <Typewriter color={pick(WHITE, GREEN)} speed={60} fontSize={40}>Hello</Typewriter>;
  if (props.kind === "scramble") return <Scramble color={pick(WHITE, GREEN)} fontSize={40}>Hello</Scramble>;
  if (props.kind === "wheel") return <NumberWheel from={0} to={pick(10, 99)} durationInFrames={1} color={pick(WHITE, GREEN)} fontSize={48} />;
  if (props.kind === "rolling") return <RollingText from="cat" to="dog" duration={2} color={pick(WHITE, GREEN)} fontSize={48} />;
  if (props.kind === "fit") return <FitText within={300} color={pick(WHITE, GREEN)}>Hello</FitText>;
  if (props.kind === "textpath") return <TextPath points={[[10, 120], [310, 60]]} width={320} height={180} fontSize={32} color={pick(WHITE, GREEN)}>Hello</TextPath>;
  if (props.kind === "marker") return <Marker kind="circle" box={pick({ x: 60, y: 50, width: 80, height: 40 }, { x: 150, y: 70, width: 100, height: 50 })} color={pick(RED, GREEN)} padding={pick(8, 20)} strokeWidth={pick(4, 10)} durationInFrames={1} />;
  if (props.kind === "marker-strike") return <Marker kind="strike" box={pick({ x: 60, y: 50, width: 80, height: 40 }, { x: 150, y: 70, width: 100, height: 50 })} color={pick(RED, GREEN)} durationInFrames={1} />;
  if (props.kind === "marker-highlight") return <Marker kind="highlight" box={pick({ x: 60, y: 50, width: 80, height: 40 }, { x: 150, y: 70, width: 100, height: 50 })} color={pick(RED, GREEN)} durationInFrames={1} />;
  if (props.kind === "zoom") return <ZoomTo rect={pick({ x: 0, y: 0, width: 160, height: 90 }, { x: 160, y: 90, width: 160, height: 90 })} durationInFrames={3}><Quadrants /></ZoomTo>;
  if (props.kind === "parallax") return <Parallax layers={[{ depth: 1, children: <Quadrants /> }]} pan={pick({ x: 0, y: 0 }, { x: 80, y: 40 })} durationInFrames={1} />;
  if (props.kind === "countflip") return <CountFlip from={0} to={pick(10, 42)} durationInFrames={1} cardColor={pick(BLUE, "#444444")} fontSize={60} />;
  if (props.kind === "clip") return <ClipTo path={pick("M 0 0 L 100 0 L 0 100 Z", "M 100 0 L 100 100 L 0 100 Z")} box={pick<[number, number]>([100, 100], [200, 100])}><View style={{ width: "100%", height: "100%", backgroundColor: RED }} /></ClipTo>;
  if (props.kind === "rays") return <LightRays origin={pick<[number, number]>([0.5, -0.15], [0.1, 0.9])} />;
  if (props.kind === "sparks") return <Sparks origin={pick<[number, number]>([0.5, 0.7], [0.2, 0.3])} colors={pick([RED], [GREEN])} speed={pick(1, 2)} />;
  if (props.kind === "snow") return <Snow wind={pick(0, 0.5)} color={pick(WHITE, RED)} speed={pick(1, 3)} />;
  if (props.kind === "captions-offset") return <Captions words={WORDS} offsetMs={pick(0, -1000)} />;
  if (props.kind === "captions-mode") return <Captions words={WORDS} mode={pick<"page" | "karaoke">("page", "karaoke")} />;
  if (props.kind === "captions-preset") return <Captions words={WORDS} preset={pick<"bold" | "neon">("bold", "neon")} />;
  if (props.kind === "captions-words") return <Captions words={pick(WORDS, OTHER)} />;
  if (props.kind === "captions-maxwords") return <Captions words={WORDS} maxWords={pick(2, 1)} />;
  if (props.kind === "captions-maxgap") return <Captions words={GAPPED} maxGapMs={pick(2000, 100)} />;
  if (props.kind === "captions-maxlines") return <Captions words={LONG} maxLines={pick(3, 1)} />;
  if (props.kind === "captions-wordstyle") return <Captions words={WORDS} wordStyle={pick({ color: RED }, { color: GREEN })} />;
  if (props.kind === "captions-activestyle") return <Captions words={WORDS} activeStyle={pick({ color: RED }, { color: BLUE })} />;
  if (props.kind === "spectrum") return <Spectrum src={props.src} kind={pick<"bars" | "line">("bars", "line")} color={pick(WHITE, GREEN)} style={{ width: 320, height: 180 }} />;
  if (props.kind === "meter") return <VolumeMeter src={props.src} color={pick(WHITE, GREEN)} />;
  if (props.kind === "waveform") return <Waveform src={props.src} color={pick(WHITE, GREEN)} style={{ width: 320, height: 180 }} />;
  if (props.kind === "pulse") return <BeatPulse src={props.src} size={160} color={pick(WHITE, GREEN)} />;
  throw new Error(`no case ${props.kind}`);
}

function Scene(props: Props) {
  return (
    <AbsoluteFill>
      <Case {...props} />
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="reactivity"
    width={320}
    height={180}
    fps={30}
    durationInFrames={60}
    background="#000000"
    defaultProps={{ kind: "circle", live: false, at: 1, src: "" }}
    component={Scene}
  />
));
