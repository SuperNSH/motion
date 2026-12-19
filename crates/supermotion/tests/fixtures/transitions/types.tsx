import { mount, View, type JSX } from "nsh";
import { AbsoluteFill, Composition, linearTiming, springTiming, transitionSeries, useTransitionProgress, type Transition } from "supermotion";

function Block(props: { color: string }) {
  return <AbsoluteFill style={{ backgroundColor: props.color }} />;
}

function Gauge() {
  const progress = useTransitionProgress();
  return (
    <AbsoluteFill style={{ backgroundColor: "#0000ff" }}>
      <View style={{ position: "absolute", left: 0, top: 0, width: progress() * 320, height: 180, backgroundColor: "#00ff00" }} />
    </AbsoluteFill>
  );
}

function Scene(props: { transition: Transition; length: number; second?: () => JSX.Element }) {
  const second = props.second ?? (() => <Block color="#0000ff" />);
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      {transitionSeries([
        { durationInFrames: props.length, component: () => <Block color="#ff0000" /> },
        { durationInFrames: props.length, transition: props.transition, component: second },
      ])}
    </AbsoluteFill>
  );
}

const CASES: Record<string, Transition> = {
  iris: { type: "iris", durationInFrames: 20 },
  "clock-wipe": { type: "clock-wipe", durationInFrames: 20, direction: "top" },
  blinds: { type: "blinds", durationInFrames: 20, direction: "left" },
  "barn-door": { type: "barn-door", durationInFrames: 20, direction: "left" },
  "circle-reveal": { type: "circle-reveal", durationInFrames: 20, direction: "top-left" },
  "diagonal-default": { type: "diagonal-wipe", durationInFrames: 20 },
  "diagonal-wipe": { type: "diagonal-wipe", durationInFrames: 20, direction: "bottom-right" },
  cube: { type: "cube", durationInFrames: 20, direction: "left" },
  push: { type: "push", durationInFrames: 20, direction: "left" },
  "slide-fade": { type: "slide-fade", durationInFrames: 20, direction: "left" },
  blur: { type: "blur", durationInFrames: 20 },
  "blur-slide": { type: "blur-slide", durationInFrames: 20, direction: "left" },
  glitch: { type: "glitch", durationInFrames: 20 },
  none: { type: "none", durationInFrames: 20 },
  dissolve: { type: "dissolve", durationInFrames: 20 },
  ripple: { type: "ripple", durationInFrames: 20 },
  swirl: { type: "swirl", durationInFrames: 20 },
  burn: { type: "burn", durationInFrames: 20 },
  pixelate: { type: "pixelate", durationInFrames: 20 },
  "glitch-seed-1": { type: "glitch", durationInFrames: 20, seed: 1 },
  "glitch-seed-2": { type: "glitch", durationInFrames: 20, seed: 2 },
  flip: { type: "flip", durationInFrames: 20, direction: "left" },
  dip: { type: "dip-to-color", durationInFrames: 20, color: "#00ff00" },
  "dip-rgb": { type: "dip-to-color", durationInFrames: 20, color: "rgb(0, 255, 0)" },
  "slide-corner": { type: "slide", durationInFrames: 20, direction: "top-right" },
  "wipe-corner": { type: "wipe", durationInFrames: 20, direction: "bottom-left" },
  "wipe-diagonal": { type: "wipe", durationInFrames: 20, direction: "top-left" },
  "linear-eased": { type: "slide", timing: linearTiming({ durationInFrames: 20, easing: (p: number) => p * p }), direction: "left" },
  "spring-slide": { type: "slide", timing: springTiming({ config: { damping: 20 } }), direction: "left" },
  overlay: { type: "none", durationInFrames: 20, overlay: () => <View style={{ position: "absolute", left: 0, top: 0, width: 320, height: 20, backgroundColor: "#ffff00" }} /> },
};

const MARKED_SCENES = ["glitch", "glitch-seed-1", "glitch-seed-2"];

const COMPOSITIONS = Object.entries(CASES).map(([id, transition]) => (
  <Composition
    key={id}
    id={id}
    width={320}
    height={180}
    fps={30}
    durationInFrames={130}
    component={() => <Scene transition={transition} length={id === "spring-slide" ? 60 : 30} second={MARKED_SCENES.includes(id) ? Marked : undefined} />}
  />
));

function Marked() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#0000ff" }}>
      <View style={{ position: "absolute", left: 200, top: 60, width: 40, height: 60, backgroundColor: "#ffffff" }} />
    </AbsoluteFill>
  );
}

function WipeGlitch(props: { direction: "right" | "bottom" }) {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      {transitionSeries([
        { durationInFrames: 30, component: () => <Block color="#ff0000" /> },
        { durationInFrames: 40, transition: { type: "wipe", direction: props.direction, durationInFrames: 10 }, component: Marked },
        { durationInFrames: 30, transition: { type: "glitch", durationInFrames: 10 }, component: () => <Block color="#00ff00" /> },
      ])}
    </AbsoluteFill>
  );
}

mount(() => [
  ...COMPOSITIONS,
  <Composition key="wipe-glitch-right" id="wipe-glitch-right" width={320} height={180} fps={30} durationInFrames={80} component={() => <WipeGlitch direction="right" />} />,
  <Composition key="wipe-glitch-bottom" id="wipe-glitch-bottom" width={320} height={180} fps={30} durationInFrames={80} component={() => <WipeGlitch direction="bottom" />} />,
  <Composition key="gauge" id="gauge" width={320} height={180} fps={30} durationInFrames={130} component={() => <Scene transition={{ type: "none", durationInFrames: 20 }} length={30} second={() => <Gauge />} />} />,
  <Composition key="gauge-eased" id="gauge-eased" width={320} height={180} fps={30} durationInFrames={130} component={() => <Scene transition={{ type: "none", timing: linearTiming({ durationInFrames: 20, easing: (p: number) => p * p }) }} length={30} second={() => <Gauge />} />} />,
  <Composition key="spring-fps" id="spring-fps" width={320} height={180} fps={30} durationInFrames={180} component={() => <Scene transition={{ type: "slide", timing: springTiming({ config: { damping: 20 } }), direction: "left" }} length={90} />} />,
]);
