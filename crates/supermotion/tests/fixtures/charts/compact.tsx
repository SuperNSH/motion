import { mount } from "nsh";
import { AbsoluteFill, BarChart, Composition, LineChart } from "supermotion";

type Props = { kind?: "line" | "bar" };

function Scene(props: Props) {
  return (
    <AbsoluteFill style={{ backgroundColor: "#ffffff" }}>
      {props.kind === "bar" ? (
        <BarChart
          width={418}
          height={272}
          title="Throughput (FPS)"
          legend
          categories={["2D Pass", "Code Pass", "GPU Pass", "3D Pass"]}
          series={[
            { name: "GPU", values: [94, 78, 66, 48] },
            { name: "CPU", values: [52, 41, 30, 18] },
          ]}
          progress={1}
        />
      ) : (
        <LineChart
          width={418}
          height={272}
          title="Frame Time (ms)"
          legend
          categories={["0s", "15s", "30s", "45s", "60s"]}
          series={[
            { name: "GPU", values: [12, 11, 14, 13, 12] },
            { name: "Budget", values: [33, 33, 33, 33, 33] },
          ]}
          curve="smooth"
          progress={1}
        />
      )}
    </AbsoluteFill>
  );
}

mount(() => <Composition id="compact" width={418} height={272} fps={30} durationInFrames={10} component={Scene} />);
