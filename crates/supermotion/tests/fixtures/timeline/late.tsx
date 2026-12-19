import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Easing, Sequence, Tl, useTimeline } from "supermotion";

function Scene() {
  const tl = useTimeline<{ dot: { w: number } }>(function* (t) {
    const dot = t.track("dot", { w: 0 });
    yield* Tl.chain(Tl.wait(5), dot.to({ w: 40 }, 10, Easing.linear));
  });
  return <View style={{ position: "absolute", left: 0, top: 0, width: tl.dot.w(), height: 6, backgroundColor: "#ffffff" }} />;
}

function Reel() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Sequence from={20} durationInFrames={30}>
        <Scene />
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="late" width={320} height={32} fps={30} durationInFrames={50} component={Reel} />);
