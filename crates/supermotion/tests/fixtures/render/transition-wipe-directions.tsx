import { mount } from "nsh";
import { AbsoluteFill, Composition, transitionSeries } from "supermotion";

function Block(props: { color: string }) {
  return <AbsoluteFill style={{ backgroundColor: props.color }} />;
}

mount(() => [
  <Composition
    id="wipe-left"
    width={320}
    height={180}
    fps={30}
    durationInFrames={30}
    component={() => (
      <AbsoluteFill>
        {transitionSeries([
          { durationInFrames: 20, component: () => <Block color="#ff0000" /> },
          {
            durationInFrames: 20,
            transition: { type: "wipe", durationInFrames: 10, direction: "left" },
            component: () => <Block color="#0000ff" />,
          },
        ])}
      </AbsoluteFill>
    )}
  />,
  <Composition
    id="wipe-right"
    width={320}
    height={180}
    fps={30}
    durationInFrames={30}
    component={() => (
      <AbsoluteFill>
        {transitionSeries([
          { durationInFrames: 20, component: () => <Block color="#ff0000" /> },
          {
            durationInFrames: 20,
            transition: { type: "wipe", durationInFrames: 10, direction: "right" },
            component: () => <Block color="#0000ff" />,
          },
        ])}
      </AbsoluteFill>
    )}
  />,
  <Composition
    id="wipe-bottom"
    width={320}
    height={180}
    fps={30}
    durationInFrames={30}
    component={() => (
      <AbsoluteFill>
        {transitionSeries([
          { durationInFrames: 20, component: () => <Block color="#ff0000" /> },
          {
            durationInFrames: 20,
            transition: { type: "wipe", durationInFrames: 10, direction: "bottom" },
            component: () => <Block color="#0000ff" />,
          },
        ])}
      </AbsoluteFill>
    )}
  />,
]);
