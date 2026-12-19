import { mount, View } from "nsh";
import { Composition, Group3D, Mesh, Points3D, Scene3D, interpolate, useCurrentFrame, type Vec3 } from "supermotion";

type Props = {
  bad?: "colors-len" | "sizes-len" | "neg-size" | "nan-pos";
  baselineNull?: boolean;
};

function PointsCloud(props: Props) {
  const frame = useCurrentFrame();

  if (props.bad === "colors-len") {
    return (
      <View style={{ width: 160, height: 120, backgroundColor: "#000000" }}>
        <Scene3D width={160} height={120} camera={{ position: [0, 0, 5], target: [0, 0, 0], fov: 45 }} environment="none" toneMapping="linear" antialias={1}>
          <Points3D positions={[[0, 0, 0], [1, 0, 0]]} colors={["#ff0000"]} />
        </Scene3D>
      </View>
    );
  }
  if (props.bad === "sizes-len") {
    return (
      <View style={{ width: 160, height: 120, backgroundColor: "#000000" }}>
        <Scene3D width={160} height={120} camera={{ position: [0, 0, 5], target: [0, 0, 0], fov: 45 }} environment="none" toneMapping="linear" antialias={1}>
          <Points3D positions={[[0, 0, 0], [1, 0, 0]]} sizes={[0.2]} />
        </Scene3D>
      </View>
    );
  }
  if (props.bad === "neg-size") {
    return (
      <View style={{ width: 160, height: 120, backgroundColor: "#000000" }}>
        <Scene3D width={160} height={120} camera={{ position: [0, 0, 5], target: [0, 0, 0], fov: 45 }} environment="none" toneMapping="linear" antialias={1}>
          <Points3D positions={[[0, 0, 0]]} size={-0.1} />
        </Scene3D>
      </View>
    );
  }
  if (props.bad === "nan-pos") {
    return (
      <View style={{ width: 160, height: 120, backgroundColor: "#000000" }}>
        <Scene3D width={160} height={120} camera={{ position: [0, 0, 5], target: [0, 0, 0], fov: 45 }} environment="none" toneMapping="linear" antialias={1}>
          <Points3D positions={[[Number("nope"), 0, 0]]} />
        </Scene3D>
      </View>
    );
  }

  const positions = (): Vec3[] => {
    const shift = interpolate(frame(), [0, 3], [-0.9, 0.9], { extrapolateRight: "clamp" });
    return [
      [shift, 0, 0.8],
      [-shift, 0, 0.8],
    ];
  };
  const colors = () => (frame() < 2 ? ["#ff2020", "#20ff20"] : ["#2080ff", "#ffff20"]);
  const sizes = () => [0.55, 0.45];
  const opacity = () => interpolate(frame(), [0, 3], [1, 0.7], { extrapolateRight: "clamp" });

  return (
    <View style={{ width: 160, height: 120, backgroundColor: "#05070d" }}>
      <Scene3D
        width={160}
        height={120}
        camera={{ position: [0, 0, 5], target: [0, 0, 0], fov: 45 }}
        environment="none"
        toneMapping="linear"
        antialias={2}
      >
        <Mesh geometry="box" args={[0.7, 0.7, 0.7]} position={[0, 0, 0]} material={{ color: "#334155", unlit: true }} />
        <Group3D position={[0, 0, 0]}>
          <Points3D
            positions={positions}
            colors={colors}
            sizes={sizes}
            opacity={opacity}
            blending="normal"
          />
        </Group3D>
      </Scene3D>
    </View>
  );
}

mount(() => <Composition id="points-cloud" width={160} height={120} fps={30} durationInFrames={4} component={PointsCloud} />);
