import { mount, Text, View } from "nsh";
import {
  AbsoluteFill,
  Arrow,
  Brace,
  Callout,
  Checkmark,
  Circle,
  Composition,
  Cross,
  Easing,
  Ellipse,
  Grid,
  Heart,
  interpolate,
  Line,
  makeCircle,
  makeSpline,
  makeStar,
  MotionPath,
  Morph,
  pathLength,
  Path,
  pointAtLength,
  Pie,
  Polygon,
  Rect,
  Ring,
  RoughCircle,
  RoughRect,
  RoughUnderline,
  Sequence,
  Spline,
  Star,
  Svg,
  Triangle,
  useCurrentFrame,
} from "supermotion";

const INK = "#f8fafc";
const MUTED = "#94a3b8";

function ramp(frame: number, from: number, to: number): number {
  return interpolate(frame, [from, to], [0, 1], {
    easing: Easing.inOut(Easing.cubic),
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });
}

function Caption(props: { x: number; y: number; text: string; size?: number; color?: string; alpha?: () => number }) {
  return (
    <Text style={{ position: "absolute", left: props.x, top: props.y, color: props.color ?? MUTED, fontSize: props.size ?? 26, fontWeight: 600, opacity: props.alpha === undefined ? 1 : props.alpha() }}>
      {props.text}
    </Text>
  );
}

function Title(props: { text: string; note: string }) {
  return (
    <View style={{ position: "absolute", left: 120, top: 70 }}>
      <Text style={{ color: INK, fontSize: 60, fontWeight: 700 }}>{props.text}</Text>
      <Text style={{ color: MUTED, fontSize: 28, fontWeight: 500, marginTop: 8 }}>{props.note}</Text>
    </View>
  );
}

const WAVE = "M 120 420 C 300 240 420 600 600 420 S 900 240 1040 420";
const ORBIT = makeCircle({ cx: 1440, cy: 420, radius: 150 });
const ZIGZAG_MITER = "M 1000 600 L 1100 460 L 1200 600 L 1300 460 L 1400 600";
const ZIGZAG_ROUND = "M 1000 820 L 1100 680 L 1200 820 L 1300 680 L 1400 820";

function PathSection() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill>
      <Title text="Path" note="draw, dash, cap and join" />
      <Path d={WAVE} stroke="#38bdf8" strokeWidth={14} cap="round" draw={() => ramp(frame(), 0, 60)} />
      <Caption x={120} y={520} text="cap round, draw 0 to 1" />
      <Path d={ORBIT} stroke="#a3e635" strokeWidth={8} dash={[26, 18]} draw={() => ramp(frame(), 10, 80)} />
      <Caption x={1290} y={585} text="dash 26 18" />
      <Path d={ZIGZAG_MITER} stroke="#f472b6" strokeWidth={20} join="miter" cap="butt" draw={() => ramp(frame(), 20, 90)} />
      <Caption x={1000} y={640} text="join miter" />
      <Path d={ZIGZAG_ROUND} stroke="#facc15" strokeWidth={20} join="round" cap="butt" draw={() => ramp(frame(), 30, 100)} />
      <Caption x={1000} y={860} text="join round" />
    </AbsoluteFill>
  );
}

const ARC_PATH = "M 120 800 C 260 480 520 480 640 760 S 1000 1000 1120 700";

function MotionSection() {
  const frame = useCurrentFrame();
  const progress = () => ramp(frame(), 0, 120);
  const star = makeStar({ cx: 1500, cy: 560, outerRadius: 170, innerRadius: 74 });
  const circle = makeCircle({ cx: 1500, cy: 560, radius: 150 });
  return (
    <AbsoluteFill>
      <Title text="MotionPath and Morph" note="children follow a curve; contours morph by arc length" />
      <Path d={ARC_PATH} stroke="#334155" strokeWidth={4} />
      <Path d={ARC_PATH} stroke="#38bdf8" strokeWidth={6} draw={progress} />
      <MotionPath d={ARC_PATH} progress={progress} orient>
        <View style={{ width: 64, height: 26, borderRadius: 6, backgroundColor: "#facc15" }} />
      </MotionPath>
      <Caption x={120} y={860} text="MotionPath with orient" />
      <Morph from={circle} to={star} progress={() => ramp(frame(), 30, 110)} stroke="#fde68a" strokeWidth={8} fill="#f59e0b" />
      <Caption x={1290} y={790} text="Morph, circle to star" />
    </AbsoluteFill>
  );
}

const PALETTE = ["#38bdf8", "#a3e635", "#f472b6", "#facc15", "#fb923c", "#818cf8"];

function ShapesSection() {
  const frame = useCurrentFrame();
  const at = (index: number) => () => ramp(frame(), index * 4, index * 4 + 40);
  const column = (index: number) => 210 + (index % 6) * 300;
  const row = (index: number) => 360 + Math.floor(index / 6) * 250;
  const names = [
    "Rect", "Circle", "Ellipse", "Triangle", "Polygon", "Star",
    "Pie", "Ring", "Arrow", "Heart", "Callout", "Spline",
    "Line", "Grid", "Brace", "Cross", "Checkmark",
  ];
  const shapes = names.map((name, index) => {
    const cx = column(index);
    const cy = row(index);
    const paint = { stroke: PALETTE[index % PALETTE.length], strokeWidth: 7, draw: at(index) };
    switch (name) {
      case "Rect":
        return <Rect x={cx - 75} y={cy - 55} width={150} height={110} radius={18} {...paint} />;
      case "Circle":
        return <Circle cx={cx} cy={cy} radius={70} {...paint} />;
      case "Ellipse":
        return <Ellipse cx={cx} cy={cy} radiusX={75} radiusY={50} {...paint} />;
      case "Triangle":
        return <Triangle x={cx - 75} y={cy - 70} width={150} height={140} {...paint} />;
      case "Polygon":
        return <Polygon cx={cx} cy={cy} radius={72} sides={6} {...paint} />;
      case "Star":
        return <Star cx={cx} cy={cy} outerRadius={74} innerRadius={32} {...paint} />;
      case "Pie":
        return <Pie cx={cx} cy={cy} radius={72} startAngle={-90} endAngle={180} {...paint} fill="#2dd4bf" stroke="none" />;
      case "Ring":
        return <Ring cx={cx} cy={cy} outerRadius={72} innerRadius={44} {...paint} fill="#c084fc" stroke="none" />;
      case "Arrow":
        return <Arrow from={[cx - 70, cy + 50]} to={[cx + 70, cy - 50]} {...paint} />;
      case "Heart":
        return <Heart x={cx - 70} y={cy - 66} size={140} {...paint} fill="#f43f5e" stroke="none" />;
      case "Callout":
        return <Callout x={cx - 75} y={cy - 60} width={150} height={100} radius={16} tail={[cx - 30, cy + 70]} {...paint} />;
      case "Spline":
        return <Spline points={[[cx - 75, cy + 30], [cx - 25, cy - 40], [cx + 25, cy + 40], [cx + 75, cy - 30]]} {...paint} />;
      case "Line":
        return <Line from={[cx - 75, cy - 40]} to={[cx + 75, cy + 40]} {...paint} />;
      case "Grid":
        return <Grid x={cx - 75} y={cy - 60} width={150} height={120} columns={4} rows={3} {...paint} strokeWidth={4} />;
      case "Brace":
        return <Brace x={cx - 40} y={cy - 75} width={50} height={150} side="right" {...paint} />;
      case "Cross":
        return <Cross cx={cx} cy={cy} size={130} {...paint} />;
      default:
        return <Checkmark x={cx - 65} y={cy - 50} width={130} height={100} {...paint} />;
    }
  });
  return (
    <AbsoluteFill>
      <Title text="Shapes" note="seventeen builders, one paint model" />
      {shapes}
      {names.map((name, index) => (
        <Caption x={column(index) - 110} y={row(index) + 96} text={name} size={24} alpha={at(index)} />
      ))}
    </AbsoluteFill>
  );
}

function RoughSection() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill>
      <Title text="Rough and Svg" note="seeded hand-drawn strokes, and SVG paths drawn on then filled" />
      <RoughRect x={180} y={380} width={320} height={200} radius={16} seed={4} stroke="#38bdf8" strokeWidth={6} draw={() => ramp(frame(), 0, 50)} />
      <Caption x={180} y={600} text="RoughRect, seed 4" alpha={() => ramp(frame(), 0, 30)} />
      <RoughCircle cx={800} cy={480} radius={110} seed={7} stroke="#fbbf24" strokeWidth={6} draw={() => ramp(frame(), 10, 60)} />
      <Caption x={690} y={620} text="RoughCircle, seed 7" alpha={() => ramp(frame(), 10, 40)} />
      <RoughUnderline x={1080} y={500} width={560} seed={9} stroke="#fb7185" strokeWidth={10} draw={() => ramp(frame(), 20, 70)} />
      <Caption x={1080} y={540} text="RoughUnderline, seed 9" alpha={() => ramp(frame(), 20, 50)} />
      <Svg
        src={'<svg viewBox="0 0 24 24"><path d="M12 21 C 5 15 2 11.5 2 8 A 5 5 0 0 1 12 6 A 5 5 0 0 1 22 8 C 22 11.5 19 15 12 21 Z" fill="#f43f5e" stroke="#fda4af" stroke-width="0.8"/></svg>'}
        width={260}
        draw={() => ramp(frame(), 40, 110)}
        style={{ position: "absolute", left: 180, top: 720 }}
      />
      <Caption x={180} y={1000} text="Svg, outline then fill" alpha={() => ramp(frame(), 40, 70)} />
      <Svg
        src={'<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9" stroke="#22d3ee" stroke-width="1"/><path d="M8 12.5l2.5 2.5L16 9.5" stroke="#22d3ee" stroke-width="1.4"/></svg>'}
        width={260}
        draw={() => ramp(frame(), 60, 130)}
        style={{ position: "absolute", left: 620, top: 720 }}
      />
      <Caption x={620} y={1000} text="Svg, stroke only" alpha={() => ramp(frame(), 60, 90)} />
    </AbsoluteFill>
  );
}

const SPLINE_POINTS: [number, number][] = [[160, 860], [460, 720], [760, 900], [1060, 760], [1360, 860]];
const SPLINE_DATA = makeSpline({ points: SPLINE_POINTS });

function MeasureSection() {
  const frame = useCurrentFrame();
  const length = pathLength(SPLINE_DATA);
  const reveal = () => ramp(frame(), 0, 40);
  return (
    <AbsoluteFill>
      <Title text="Measure" note="pathLength and pointAtLength on the same curve" />
      <Spline points={SPLINE_POINTS} stroke="#818cf8" strokeWidth={8} draw={reveal} />
      <Path
        d={() => {
          const point = pointAtLength(SPLINE_DATA, length * ramp(frame(), 0, 90));
          return makeCircle({ cx: point.x, cy: point.y, radius: 16 });
        }}
        fill="#f8fafc"
        stroke="none"
      />
      <Caption x={160} y={980} text={`pathLength ${Math.round(length)} px`} size={36} color={INK} />
    </AbsoluteFill>
  );
}

function Reel() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1120" }}>
      <Sequence from={0} durationInFrames={100}>
        <PathSection />
      </Sequence>
      <Sequence from={100} durationInFrames={120}>
        <MotionSection />
      </Sequence>
      <Sequence from={220} durationInFrames={120}>
        <ShapesSection />
      </Sequence>
      <Sequence from={340} durationInFrames={60}>
        <RoughSection />
      </Sequence>
      <Sequence from={400} durationInFrames={50}>
        <MeasureSection />
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="shapes" width={1920} height={1080} fps={30} durationInFrames={450} component={Reel} />
));
