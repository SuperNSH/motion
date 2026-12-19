import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, Easing, interpolate, interpolateColors, measureSpring, noise, random, spring, stagger } from "supermotion";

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

close("interp left clamp", interpolate(-5, [0, 10], [0, 100], { extrapolateLeft: "clamp" }), 0);
close("interp right clamp", interpolate(15, [0, 10], [0, 100], { extrapolateRight: "clamp" }), 100);
close("interp reverse", interpolate(5, [0, 10], [100, 0]), 50);
close("interp last exact", interpolate(10, [0, 10], [0, 100]), 100);
close("interp extend", interpolate(20, [0, 10], [0, 100]), 200);
ok("interp identity", interpolate(-5, [0, 10], [0, 100], { extrapolateLeft: "identity" }) === -5);
rejects("interp descending", () => interpolate(5, [10, 0], [0, 10]));
rejects("interp flat", () => interpolate(5, [0, 0], [0, 10]));
rejects("interp one point", () => interpolate(5, [0], [0]));
rejects("interp lengths", () => interpolate(5, [0, 10], [0]));

const curve = Easing.bezier(0.42, 0, 0.58, 1);
close("bezier 0", curve(0), 0);
close("bezier 1", curve(1), 1);
close("bezier half", curve(0.5), 0.5, 1e-3);
close("ease out", Easing.out(Easing.quad)(0.5), 0.75);
close("ease in out", Easing.inOut(Easing.quad)(0.25), 0.125);

close("spring from", spring({ frame: 0, fps: 30, from: 10, to: 20 }), 10);
close("spring negative frame", spring({ frame: -5, fps: 30, from: 10, to: 20 }), 10);
ok("spring settles", Math.abs(spring({ frame: 300, fps: 30 }) - 1) < 0.001);
ok("spring duration end", spring({ frame: 20, fps: 30, durationInFrames: 20 }) === 1);
ok("spring duration past", spring({ frame: 40, fps: 30, durationInFrames: 20 }) === 1);
ok("spring overshoot", spring({ frame: 8, fps: 30 }) > 1);

let sum = 0;
let inRange = true;
for (let i = 0; i < 50000; i++) {
  const value = random(i);
  if (!(value >= 0 && value < 1)) inRange = false;
  sum += value;
}
ok("random in range", inRange);
close("random mean", sum / 50000, 0.5, 0.02);
ok("random repeat", random("same") === random("same"));
ok("random distinct", random("a") !== random("b"));

let noiseInRange = true;
for (let x = -20; x <= 20; x += 0.25) {
  const value = noise(x);
  if (!(value >= -1 && value <= 1)) noiseInRange = false;
}
ok("noise in range", noiseInRange);
close("noise continuous", noise(2.9999), noise(3), 0.01);
ok("noise repeat", noise(1.5, 7) === noise(1.5, 7));
ok("stagger", stagger(4, 2) === 8);

ok("colors fade from transparent", interpolateColors(0.5, [0, 1], ["transparent", "#ff0000"]) === "rgba(255, 0, 0, 0.5)");
ok("colors midpoint", interpolateColors(0.5, [0, 1], ["#000", "#fff"]) === "rgba(128, 128, 128, 1)");
ok("colors rgba input", interpolateColors(1, [0, 1], ["rgba(0, 0, 255, 0.2)", "rgb(0, 0, 255)"]) === "rgba(0, 0, 255, 1)");
ok("colors eight digit", interpolateColors(0, [0, 1], ["#ff000080", "#ff0000"]) === "rgba(255, 0, 0, 0.502)");
ok("colors clamp", interpolateColors(5, [0, 1], ["#000", "#fff"], { extrapolateRight: "clamp" }) === "rgba(255, 255, 255, 1)");
rejects("colors named", () => interpolateColors(0, [0, 1], ["red", "#000"]));
rejects("colors percent", () => interpolateColors(0, [0, 1], ["rgb(100%, 0%, 0%)", "#000"]));

const settled = measureSpring({ fps: 30 });
ok("measureSpring whole frames", Number.isInteger(settled) && settled > 0);
ok("measureSpring settles", Math.abs(1 - spring({ frame: settled, fps: 30 })) < 0.0015);
ok("measureSpring damping", measureSpring({ fps: 30, config: { damping: 20 } }) < settled);
ok("measureSpring threshold", measureSpring({ fps: 30, threshold: 0.01 }) < settled);
rejects("measureSpring undamped", () => measureSpring({ fps: 30, config: { damping: 0 } }));
rejects("measureSpring threshold range", () => measureSpring({ fps: 30, threshold: 1 }));
rejects("colors identity", () => interpolateColors(0, [0, 1], ["#000", "#fff"], { extrapolateLeft: "identity" }));

const overdamped = spring({ frame: 300, fps: 30, config: { damping: 200 } });
ok("spring overdamped value", Number.isFinite(overdamped) && overdamped > 0.99 && overdamped < 1);
ok("spring overdamped far", Number.isFinite(spring({ frame: 100000, fps: 30, config: { damping: 600 } })));
ok("measureSpring overdamped", measureSpring({ fps: 30, config: { damping: 200 } }) > 400);
for (const config of [{}, { damping: 20 }, { damping: 200 }]) {
  const frame = measureSpring({ fps: 30, config });
  const off = (at: number) => Math.abs(1 - spring({ frame: at, fps: 30, config }));
  ok("measureSpring settles " + JSON.stringify(config), off(frame) < 0.0015);
  const before = Array.from({ length: 10 }, (_, i) => off(frame - 1 - i));
  ok("measureSpring is first " + JSON.stringify(config), Math.max(...before) > 0.001);
}

const stops = ["#f8fafc", "#38bdf8", "#0f172a"];
const sameStops = ["#F8FAFC", "#38BDF8", "#0F172A"];
const sweep = (colors: string[], space: "rgb" | "oklab" | "oklch" | "hsl") =>
  [0, 20, 45, 70, 90].map((at) => interpolateColors(at, [0, 45, 90], colors, { space })).join(" ");
const inHsl = sweep(stops, "hsl");
ok("colors cache per space", sweep(stops, "oklab") === sweep(sameStops, "oklab"));
ok("colors cache per space back", sweep(stops, "hsl") === inHsl && sweep(stops, "oklch") === sweep(sameStops, "oklch"));
for (let i = 0; i < 1500; i++) interpolateColors(0.5, [0, 1], [`rgb(${i % 256}, 9, 9)`, `rgb(9, ${i >> 3}, 9)`], { space: "oklab" });
ok("colors cache past its limit", sweep(stops, "hsl") === inHsl && sweep(stops, "rgb") === sweep(sameStops, "rgb"));
rejects("colors bad stop after cached stops", () => interpolateColors(0, [0, 1], ["#f8fafc", "#38bdf8x"]));

function Scene() {
  return <AbsoluteFill><Text>{failures.length === 0 ? "ok" : failures.join("\n")}</Text></AbsoluteFill>;
}

mount(() => <Composition id="math-check" width={320} height={180} fps={30} durationInFrames={2} component={Scene} />);
