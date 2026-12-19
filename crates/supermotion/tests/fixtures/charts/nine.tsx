import { mount } from "nsh";
import { BarChart, Composition } from "supermotion";

const SERIES = Array.from({ length: 9 }, (_, index) => ({ name: "s" + index, values: [index + 1] }));

function Scene() {
  return <BarChart width={400} height={300} categories={["a"]} series={SERIES} />;
}

mount(() => <Composition id="nine" width={400} height={300} fps={30} durationInFrames={2} component={Scene} />);
