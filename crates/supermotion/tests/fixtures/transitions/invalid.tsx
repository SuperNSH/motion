import { mount, View, type JSX } from "nsh";
import { AbsoluteFill, Camera, CameraLayer, Composition, linearTiming, shake, transitionSeries, type Transition } from "supermotion";

function Block(props: { color: string }) {
  return <AbsoluteFill style={{ backgroundColor: props.color }} />;
}

function Scene(props: { transition: Transition }) {
  return (
    <AbsoluteFill>
      {transitionSeries([
        { durationInFrames: 20, component: () => <Block color="#ff0000" /> },
        { durationInFrames: 20, transition: props.transition, component: () => <Block color="#0000ff" /> },
      ])}
    </AbsoluteFill>
  );
}

const CASES: Record<string, () => JSX.Element> = {
  "bad-type": () => <Scene transition={{ type: "sideways" as Transition["type"], durationInFrames: 10 }} />,
  "bad-direction": () => <Scene transition={{ type: "slide", direction: "up" as Transition["direction"] & string, durationInFrames: 10 }} />,
  "bad-axis": () => <Scene transition={{ type: "flip", direction: "top-left", durationInFrames: 10 }} />,
  "bad-timing": () => <Scene transition={{ type: "slide", timing: linearTiming({ durationInFrames: 10 }), durationInFrames: 10 }} />,
  "bad-duration": () => <Scene transition={{ type: "slide", durationInFrames: 0 }} />,
  "bad-linear": () => <Scene transition={{ type: "slide", timing: linearTiming({ durationInFrames: 1.5 }) }} />,
  "bad-color": () => <Scene transition={{ type: "dip-to-color", durationInFrames: 10, color: "red-ish" }} />,
  "color-on-slide": () => <Scene transition={{ type: "slide", durationInFrames: 10, color: "#ffffff" }} />,
  "direction-on-iris": () => <Scene transition={{ type: "iris", direction: "left", durationInFrames: 10 }} />,
  "seed-on-slide": () => <Scene transition={{ type: "slide", seed: 3, durationInFrames: 10 }} />,
  "bad-seed": () => <Scene transition={{ type: "glitch", seed: 1.5, durationInFrames: 10 }} />,
  "bad-rgb": () => <Scene transition={{ type: "dip-to-color", durationInFrames: 10, color: "rgb(banana)" }} />,
  "bad-zoom": () => (
    <AbsoluteFill>
      <Camera zoom={0}>
        <CameraLayer>
          <View style={{ width: 10, height: 10 }} />
        </CameraLayer>
      </Camera>
    </AbsoluteFill>
  ),
  "bad-shake": () => {
    shake({ seed: 1.5, amp: 4, freq: 0.2 });
    return <AbsoluteFill />;
  },
};

mount(() =>
  Object.entries(CASES).map(([id, component]) => (
    <Composition key={id} id={id} width={320} height={180} fps={30} durationInFrames={40} component={component} />
  )),
);
