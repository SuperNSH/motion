import { mount } from "nsh";
import { AbsoluteFill, Composition, FunctionPlot, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <FunctionPlot width={640} height={360} progress={1} y={[-2, 2]} fn={(x: number) => Math.sin(x + frame() / 6)} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="live" width={640} height={360} fps={30} durationInFrames={40} component={Scene} />);
