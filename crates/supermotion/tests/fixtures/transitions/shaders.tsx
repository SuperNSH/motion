import { mount, signal, untracked, View, type JSX } from "nsh";
import { AbsoluteFill, Composition, transitionSeries, type Transition } from "supermotion";

const mounts = signal(0);

function Block(props: { color: string }) {
  return <AbsoluteFill style={{ backgroundColor: props.color }} />;
}

function Counted() {
  mounts.set(untracked(mounts) + 1);
  return (
    <AbsoluteFill style={{ backgroundColor: "#0000ff" }}>
      <View style={{ position: "absolute", left: 0, top: 0, width: mounts() * 20, height: 12, backgroundColor: "#ffff00" }} />
    </AbsoluteFill>
  );
}

function Marker() {
  return <View style={{ position: "absolute", left: 280, top: 160, width: 20, height: 10, backgroundColor: "#ffffff" }} />;
}

function Scene(props: { transition: Transition; second: () => JSX.Element }) {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      {transitionSeries([
        { durationInFrames: 30, component: () => <Block color="#ff0000" /> },
        { durationInFrames: 30, transition: props.transition, component: props.second },
      ])}
    </AbsoluteFill>
  );
}

const CASES: Record<string, [Transition, () => JSX.Element]> = {
  "glitch-counted": [{ type: "glitch", durationInFrames: 20 }, Counted],
  "dissolve-onto-transparent": [{ type: "dissolve", durationInFrames: 20 }, Marker],
  "burn-onto-transparent": [{ type: "burn", durationInFrames: 20 }, Marker],
  "wipe-feather": [{ type: "wipe", direction: "left", durationInFrames: 20, feather: 0.25 }, () => <Block color="#0000ff" />],
  "clock-feather": [{ type: "clock-wipe", direction: "top", durationInFrames: 20, feather: 0.2 }, () => <Block color="#0000ff" />],
  "blinds-feather": [{ type: "blinds", direction: "left", durationInFrames: 20, feather: 0.5 }, () => <Block color="#0000ff" />],
  "barn-feather": [{ type: "barn-door", direction: "left", durationInFrames: 20, feather: 0.3 }, () => <Block color="#0000ff" />],
  "feather-on-fade": [{ type: "fade", durationInFrames: 20, feather: 0.2 }, () => <Block color="#0000ff" />],
};

mount(() =>
  Object.entries(CASES).map(([id, [transition, second]]) => (
    <Composition key={id} id={id} width={320} height={180} fps={30} durationInFrames={50} component={() => <Scene transition={transition} second={second} />} />
  )),
);
