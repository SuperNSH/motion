import { mount, Text, View } from "nsh";
import {
  AbsoluteFill,
  breakLines,
  centerPath,
  Composition,
  cutPath,
  Easing,
  evolvePath,
  getSubpaths,
  interpolate,
  interpolatePaths,
  measureSpring,
  noise4D,
  pathBounds,
  pathLength,
  pointAtLength,
  spring,
  textFit,
  useTextFit,
  warpPath,
} from "supermotion";

const failures: string[] = [];
const close = (name: string, actual: number, expected: number, tolerance = 1e-9) => {
  if (!(Math.abs(actual - expected) <= tolerance)) failures.push(`${name}: ${actual} != ${expected}`);
};
const ok = (name: string, value: boolean) => {
  if (!value) failures.push(name);
};
const rejects = (name: string, run: () => void) => {
  try {
    run();
    failures.push(`${name}: accepted`);
  } catch {
    return;
  }
};

close("wrap right", interpolate(15, [0, 10], [0, 100], { extrapolateRight: "wrap" }), 50);
close("wrap left", interpolate(-2, [0, 10], [0, 100], { extrapolateLeft: "wrap" }), 80);
close("wrap multiple", interpolate(20, [0, 10], [0, 100], { extrapolateRight: "wrap" }), 0);
close("posterize step", interpolate(3, [0, 10], [0, 100], { posterize: 4 }), 25);
close("posterize below a step", interpolate(9.9, [0, 10], [0, 100], { posterize: 4 }), 75);
close("posterize end", interpolate(10, [0, 10], [0, 100], { posterize: 4 }), 100);
close("posterize falling", interpolate(3, [0, 10], [100, 0], { posterize: 4 }), 75);
close("posterize a falling segment", interpolate(1.3, [0, 1, 2], [0, 1, 0], { posterize: 4 }), 0.75);
close("posterize a rising segment", interpolate(0.3, [0, 1, 2], [0, 1, 0], { posterize: 4 }), 0.25);
close("posterize a partial return", interpolate(1.3, [0, 1, 2], [0, 100, 50], { posterize: 4 }), 87.5);
rejects("posterize zero", () => interpolate(3, [0, 10], [0, 100], { posterize: 0 }));
rejects("posterize fraction", () => interpolate(3, [0, 10], [0, 100], { posterize: 1.5 }));
const eases = [Easing.quad, Easing.linear];
close("easing per segment first", interpolate(5, [0, 10, 20], [0, 100, 200], { easing: eases }), 25);
close("easing per segment second", interpolate(15, [0, 10, 20], [0, 100, 200], { easing: eases }), 150);
rejects("easing list length", () => interpolate(5, [0, 10, 20], [0, 100, 200], { easing: [Easing.quad] }));

ok("spring reverse start", spring({ frame: 0, fps: 30, durationInFrames: 20, reverse: true }) === 1);
ok("spring reverse end", spring({ frame: 20, fps: 30, durationInFrames: 20, reverse: true }) === 0);
const settle = measureSpring({ fps: 30 });
ok("spring reverse natural end", spring({ frame: settle, fps: 30, reverse: true }) === 0);
close("spring reverse natural start", spring({ frame: 0, fps: 30, reverse: true }), 1, 0.0015);
close(
  "spring reverse mirrors",
  spring({ frame: 5, fps: 30, durationInFrames: 20, reverse: true }),
  spring({ frame: 15, fps: 30, durationInFrames: 20 }),
);
const loose = spring({ frame: 10, fps: 30, durationInFrames: 30, durationRestThreshold: 0.05 });
ok("rest threshold changes the stretch", loose !== spring({ frame: 10, fps: 30, durationInFrames: 30 }));
rejects("rest threshold range", () => spring({ frame: 1, fps: 30, durationInFrames: 30, durationRestThreshold: 1 }));

let inRange = true;
for (let i = 0; i < 400; i++) {
  const value = noise4D(7, i * 0.37, i * 0.21, i * 0.13, i * 0.07);
  if (!(value >= -1 && value <= 1)) inRange = false;
}
ok("noise4D in range", inRange);
ok("noise4D lattice", noise4D(0, 1, 2, 3, 4) === 0);
ok("noise4D repeat", noise4D("seed", 0.3, 0.4, 0.5, 0.6) === noise4D("seed", 0.3, 0.4, 0.5, 0.6));
ok("noise4D seed", noise4D("a", 0.3, 0.4, 0.5, 0.6) !== noise4D("b", 0.3, 0.4, 0.5, 0.6));
ok("noise4D w", noise4D(0, 0.3, 0.4, 0.5, 0.6) !== noise4D(0, 0.3, 0.4, 0.5, 1.6));
close("noise4D continuous", noise4D(0, 0.5, 0.5, 0.5, 2.9999), noise4D(0, 0.5, 0.5, 0.5, 3), 0.01);

const line = "M0 0 L100 0";
close("cutPath", pathLength(cutPath(line, 40)), 40, 1e-6);
close("evolvePath", pathLength(evolvePath(0.25, line)), 25, 1e-6);
close("evolvePath whole", pathLength(evolvePath(1, line)), 100, 1e-6);
ok("evolvePath none", evolvePath(0, line).length === 0);
const parts = getSubpaths("M0 0 L10 0 M20 0 L30 0");
ok("getSubpaths count", parts.length === 2);
close("getSubpaths second", pathBounds(parts[1]).x, 20, 1e-9);
const centred = pathBounds(centerPath("M0 0 L10 0 L10 10 Z", 100, 100));
ok("centerPath", centred.x === 45 && centred.y === 45 && centred.width === 10);
const warped = warpPath(line, ({ x, y }) => ({ x, y: y + x / 10 }));
const end = pointAtLength(warped, pathLength(warped));
close("warpPath end x", end.x, 100, 1e-6);
close("warpPath end y", end.y, 10, 1e-6);
const bent = warpPath(line, ({ x, y }) => ({ x, y: y + Math.sin((x / 100) * Math.PI) * 20 }));
close("warpPath follows a curve", pathBounds(bent).height, 20, 0.5);
const pair = ["M0 0 L10 0", "M0 10 L10 10"];
close("interpolatePaths middle", pathBounds(interpolatePaths(0.5, [0, 1], pair)).y, 5, 1e-6);
close("interpolatePaths clamps", pathBounds(interpolatePaths(2, [0, 1], pair)).y, 10, 1e-6);
rejects("interpolatePaths infinite range", () => interpolatePaths(0.5, [0, Infinity], pair));
rejects("interpolatePaths NaN range", () => interpolatePaths(0.5, [NaN, 1], pair));
close("interpolatePaths three", pathBounds(interpolatePaths(1.5, [0, 1, 2], [...pair, "M0 30 L10 30"])).y, 20, 1e-6);

const SENTENCE = "Hello wonderful world";
const style = { fontSize: 20 };

function Scene() {
  const cut = textFit(SENTENCE, 120, style, "ellipsis");
  const clipped = textFit(SENTENCE, 120, style, "clip");
  const custom = useTextFit({ text: SENTENCE, maxWidth: 120, overflow: "~", ...style });
  const fits = textFit("Hi", 500, style);
  const lines = breakLines("one two three four five six", 100, style);
  const all = () => {
    const found = [...failures];
    const check = (name: string, value: boolean) => {
      if (!value) found.push(name);
    };
    check("textFit ellipsis", cut().truncated && cut().text.endsWith("…") && cut().width <= 120);
    check("textFit clip", clipped().truncated && SENTENCE.startsWith(clipped().text) && clipped().width <= 120);
    check("useTextFit custom", custom().text.endsWith("~"));
    check("textFit fits", fits().text === "Hi" && !fits().truncated);
    check("breakLines", lines().length > 1 && lines().map((text) => text.trim()).join(" ") === "one two three four five six");
    return found;
  };
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <View style={{ width: 20, height: 20, backgroundColor: all().length === 0 ? "#00ff00" : "#ff0000" }} />
      <Text style={{ color: "#ffffff", fontSize: 12 }}>{all().join("; ")}</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="check" width={640} height={200} fps={30} durationInFrames={1} component={Scene} />);
