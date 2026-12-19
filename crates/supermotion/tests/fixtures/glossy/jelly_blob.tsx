import { mount } from "nsh";
import { Composition, GlossyJelly } from "supermotion";

const SHAPES = [
  { kind: "circle", x: -0.45, size: 0.34 },
  { kind: "circle", x: 0.45, size: 0.34 },
] as const;

const COLORS = ["#c4b5fd", "#8b5cf6", "#312e81"] as const;

mount(() => [
  <Composition
    id="smooth"
    width={240}
    height={160}
    fps={30}
    durationInFrames={4}
    background="#060a12"
    component={() => (
      <GlossyJelly shapes={SHAPES} smoothness={0.8} colors={COLORS} width={240} height={160} glow={0} />
    )}
  />,
  <Composition
    id="hard"
    width={240}
    height={160}
    fps={30}
    durationInFrames={4}
    background="#060a12"
    component={() => <GlossyJelly shapes={SHAPES} smoothness={0} colors={COLORS} width={240} height={160} glow={0} />}
  />,
]);