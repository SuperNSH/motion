import { mount } from "nsh";
import { Composition, PieChart } from "supermotion";

type Props = { values: number[] };

function Scene(props: Props) {
  return (
    <PieChart
      width={960}
      height={540}
      progress={1}
      data={props.values.map((value, index) => ({
        label: "slice " + index,
        value,
        color: index === 0 ? "#ff0000" : "#00ff00",
      }))}
    />
  );
}

mount(() => (
  <Composition
    id="pie"
    width={960}
    height={540}
    fps={30}
    durationInFrames={2}
    component={Scene}
    defaultProps={{ values: [3, 0] }}
  />
));
