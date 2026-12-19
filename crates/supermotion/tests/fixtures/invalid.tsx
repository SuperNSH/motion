import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, Easing, interpolate, spring } from "supermotion";

const failures: string[] = [];
function rejects(name: string, run: () => void) {
  try {
    run();
    failures.push(`${name}: accepted`);
  } catch (error) {
    failures.push(`${name}: ${(error as Error).message}`);
  }
}

rejects("interpolate input", () => interpolate(NaN, [0, 1], [0, 1]));
rejects("interpolate range", () => interpolate(0.5, [0, NaN], [0, 1]));
rejects("bezier x", () => Easing.bezier(1.5, 0, 0.5, 1));
rejects("bezier y", () => Easing.bezier(0.5, NaN, 0.5, 1));
rejects("spring frame", () => spring({ frame: NaN, fps: 30 }));
rejects("spring mass", () => spring({ frame: 0, fps: 30, config: { mass: Infinity } }));
rejects("spring stiffness", () => spring({ frame: 0, fps: 30, config: { stiffness: Infinity } }));
rejects("spring duration", () => spring({ frame: 0, fps: 30, durationInFrames: 0 }));

function Scene() {
  return <AbsoluteFill><Text>{failures.join("\n")}</Text></AbsoluteFill>;
}

mount(() => <Composition id="invalid" width={320} height={180} fps={30} durationInFrames={2} component={Scene} />);
