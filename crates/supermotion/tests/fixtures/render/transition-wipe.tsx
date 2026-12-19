import { mount, View } from "nsh";
import { AbsoluteFill, Composition, transitionSeries } from "supermotion";

function Block(props: { color: string }) {
  return <AbsoluteFill style={{ backgroundColor: props.color }} />;
}

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      {transitionSeries([
        { durationInFrames: 20, component: () => <Block color="#ff0000" /> },
        {
          durationInFrames: 20,
          transition: { type: "wipe", durationInFrames: 10, direction: "top" },
          component: () => <Block color="#0000ff" />,
        },
      ])}
    </AbsoluteFill>
  );
}

mount(() => <Composition id="wipe" width={320} height={180} fps={30} durationInFrames={30} component={Scene} />);
