import { mount, View } from "nsh";
import {
  AbsoluteFill,
  Arrow,
  Circle,
  Composition,
  Line,
  Morph,
  RoughUnderline,
  useCurrentFrame,
} from "nsh-motion";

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
  // why: a live prop changes after mount, so a value read once at mount shows the wrong frame.
  function pick<T>(before: T, after: T): T {
    return props.live && frame() < props.at ? before : after;
  }
  if (props.kind === "circle") return <Circle cx={160} cy={90} radius={60} fill={pick(RED, GREEN)} />;
  if (props.kind === "line") return <Line from={[40, 90]} to={[280, 90]} stroke={pick(RED, BLUE)} strokeWidth={pick(4, 30)} cap={pick<"butt" | "round">("butt", "round")} />;
  if (props.kind === "arrow") return <Arrow from={[40, 150]} to={[280, 30]} stroke={RED} strokeWidth={8} dash={pick<number[]>([], [14, 10])} join={pick<"round" | "miter">("round", "miter")} />;
  if (props.kind === "morph") return <Morph from="M 40 90 L 280 90" to="M 40 40 L 280 140" progress={0.5} stroke={pick(RED, GREEN)} strokeWidth={10} />;
  if (props.kind === "rough") return <RoughUnderline x={pick(20, 60)} y={pick(60, 120)} width={pick(80, 200)} roughness={pick(0, 6)} stroke={RED} strokeWidth={8} />;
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
