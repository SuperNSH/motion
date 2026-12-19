import { mount, View } from "nsh";
import { Composition, Edges3D, Group3D, Mesh, Scene3D, useCurrentFrame, type Vec3 } from "supermotion";

type Props = {
  bad?: "missing" | "both" | "bad-threshold" | "bad-width" | "bad-opacity" | "bad-geom";
};

function EdgesShowcase(props: Props) {
  const frame = useCurrentFrame();

  if (props.bad === "missing") {
    return (
      <View style={{ width: 240, height: 180, backgroundColor: "#000000" }}>
        <Scene3D width={240} height={180} camera={{ position: [0, 0, 5], target: [0, 0, 0], fov: 40 }} environment="none">
          <Edges3D />
        </Scene3D>
      </View>
    );
  }
  if (props.bad === "both") {
    return (
      <View style={{ width: 240, height: 180, backgroundColor: "#000000" }}>
        <Scene3D width={240} height={180} camera={{ position: [0, 0, 5], target: [0, 0, 0], fov: 40 }} environment="none">
          <Edges3D geometry="box" src="cube.glb" />
        </Scene3D>
      </View>
    );
  }
  if (props.bad === "bad-threshold") {
    return (
      <View style={{ width: 240, height: 180, backgroundColor: "#000000" }}>
        <Scene3D width={240} height={180} camera={{ position: [0, 0, 5], target: [0, 0, 0], fov: 40 }} environment="none">
          <Edges3D geometry="box" threshold={() => 200} />
        </Scene3D>
      </View>
    );
  }
  if (props.bad === "bad-width") {
    return (
      <View style={{ width: 240, height: 180, backgroundColor: "#000000" }}>
        <Scene3D width={240} height={180} camera={{ position: [0, 0, 5], target: [0, 0, 0], fov: 40 }} environment="none">
          <Edges3D geometry="box" width={0} />
        </Scene3D>
      </View>
    );
  }
  if (props.bad === "bad-opacity") {
    return (
      <View style={{ width: 240, height: 180, backgroundColor: "#000000" }}>
        <Scene3D width={240} height={180} camera={{ position: [0, 0, 5], target: [0, 0, 0], fov: 40 }} environment="none">
          <Edges3D geometry="box" opacity={-0.1} />
        </Scene3D>
      </View>
    );
  }
  if (props.bad === "bad-geom") {
    return (
      <View style={{ width: 240, height: 180, backgroundColor: "#000000" }}>
        <Scene3D width={240} height={180} camera={{ position: [0, 0, 5], target: [0, 0, 0], fov: 40 }} environment="none">
          <Edges3D geometry={"pyramid" as never} />
        </Scene3D>
      </View>
    );
  }

  const rot = (): Vec3 => [0, frame() * 20, 0];
  const color = () => (frame() < 2 ? "#ffffff" : "#38bdf8");
  const opacity = () => (frame() === 3 ? 0.5 : 1);
  const threshold = () => (frame() === 2 ? 95 : 15);

  return (
    <View style={{ width: 240, height: 180, backgroundColor: "#05070d" }}>
      <Scene3D
        width={240}
        height={180}
        camera={{ position: [2.6, 1.2, 3.2], target: [0, 0, 0], fov: 40 }}
        environment="none"
        toneMapping="linear"
        antialias={4}
      >
        <Group3D rotation={rot}>
          <Mesh geometry="box" args={[1.4, 1.4, 1.4]} material={{ color: "#111827", unlit: true }} />
          <Edges3D
            geometry="box"
            args={[1.4, 1.4, 1.4]}
            color={color}
            width={0.035}
            opacity={opacity}
            threshold={threshold}
          />
        </Group3D>
      </Scene3D>
    </View>
  );
}

mount(() => <Composition id="edges-cube" width={240} height={180} fps={30} durationInFrames={4} component={EdgesShowcase} />);
