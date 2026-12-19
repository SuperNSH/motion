import { mount } from "nsh";
import { Composition, LineChart } from "supermotion";

type Props = { values: (number | null)[] };

function Scene(props: Props) {
  return (
    <LineChart
      width={400}
      height={300}
      categories={props.values.map((_, index) => "c" + index)}
      series={[{ name: "s", values: props.values.map((value) => value ?? NaN), color: "#ff0000" }]}
      progress={1}
    />
  );
}

mount(() => (
  <Composition
    id="lines"
    width={400}
    height={300}
    fps={30}
    durationInFrames={2}
    component={Scene}
    defaultProps={{ values: [1, 2, 3] }}
  />
));
