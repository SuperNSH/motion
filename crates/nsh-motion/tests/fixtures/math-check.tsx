import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, Easing, interpolate, noise, random, spring, stagger } from "nsh-motion";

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
    // The error is the behaviour.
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

function Scene() {
  return <AbsoluteFill><Text>{failures.length === 0 ? "ok" : failures.join("\n")}</Text></AbsoluteFill>;
}

mount(() => <Composition id="math-check" width={320} height={180} fps={30} durationInFrames={2} component={Scene} />);
