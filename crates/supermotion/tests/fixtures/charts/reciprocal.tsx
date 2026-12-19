import { mount } from "nsh";
import { Composition, FunctionPlot } from "supermotion";

function Scene() {
  return (
    <FunctionPlot
      width={600}
      height={400}
      fn={(x: number) => 1 / x}
      x={[-1, 1]}
      y={[-5, 5]}
      color="#ff0000"
      progress={1}
    />
  );
}

mount(() => <Composition id="reciprocal" width={600} height={400} fps={30} durationInFrames={2} component={Scene} />);
