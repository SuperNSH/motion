import { mount } from "nsh";
import { BarChart, Composition } from "supermotion";

type Props = { values: number[]; categories: string[] | null; progress: number | null; theme?: string };

function Scene(props: Props) {
  return (
    <BarChart
      width={400}
      height={300}
      categories={props.categories ?? props.values.map((_, index) => "c" + index)}
      series={[{ name: "s", values: props.values, color: "#ff0000" }]}
      progress={props.progress ?? undefined}
      theme={props.theme === "light" ? "light" : "dark"}
    />
  );
}

mount(() => (
  <Composition
    id="bars"
    width={400}
    height={300}
    fps={30}
    durationInFrames={120}
    component={Scene}
    defaultProps={{ values: [10], categories: null, progress: null }}
  />
));
