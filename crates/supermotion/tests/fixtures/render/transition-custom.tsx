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
          transition: { type: (progress: number, entering: boolean) => ({ opacity: entering ? progress : 1 - progress }), durationInFrames: 10 },
          component: () => <Block color="#0000ff" />,
        },
      ])}
    </AbsoluteFill>
  );
}

mount(() => <Composition id="custom" width={320} height={180} fps={30} durationInFrames={30} component={Scene} />);
