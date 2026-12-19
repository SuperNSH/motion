import { mount, View } from "nsh";
import { Composition, Light, Mesh, Scene3D, interpolate, useCurrentFrame } from "supermotion";

type Props = {
  mode?: "none" | "null" | "zero-aperture" | "zero-blur" | "bad-focus" | "bad-aperture" | "bad-blur" | "nan";
};

function DofRack() {
  const frame = useCurrentFrame();
  const focus = () => interpolate(frame(), [0, 3], [2.9, 11.9], { extrapolateRight: "clamp" });

  return (
    <View style={{ width: 240, height: 180, backgroundColor: "#0a0e18" }}>
      <Scene3D
        width={240}
        height={180}
        camera={{ position: [0, 0, 6], target: [0, 0, 0], fov: 45, near: 0.5, far: 30 }}
        environment="none"
        background="#0a0e18"
        antialias={1}
        toneMapping="linear"
        dof={() => ({ focusDistance: focus(), aperture: 0.9, maxBlur: 0.05 })}
      >
        <Light type="ambient" intensity={1} />
        <Mesh
          geometry="box"
          args={[0.9, 0.9, 0.2]}
          position={[-0.8, 0, 3.0]}
          material={{ color: "#ff4433", unlit: true }}
        />
        <Mesh
          geometry="box"
          args={[3.6, 3.6, 0.2]}
          position={[3.2, 0, -6.0]}
          material={{ color: "#33bbff", unlit: true }}
        />
      </Scene3D>
    </View>
  );
}

function DofBaseline(props: Props) {
  const dofProp = (() => {
    switch (props.mode) {
      case "null":
        return null;
      case "zero-aperture":
        return { focusDistance: 2.9, aperture: 0, maxBlur: 0.05 };
      case "zero-blur":
        return { focusDistance: 2.9, aperture: 0.9, maxBlur: 0 };
      case "bad-focus":
        return { focusDistance: 0 };
      case "bad-aperture":
        return { aperture: -0.1 };
      case "bad-blur":
        return { maxBlur: 0.15 };
      case "nan":
        return { focusDistance: Number("nope") };
      default:
        return undefined;
    }
  })();

  return (
    <View style={{ width: 240, height: 180, backgroundColor: "#0a0e18" }}>
      <Scene3D
        width={240}
        height={180}
        camera={{ position: [0, 0, 6], target: [0, 0, 0], fov: 45, near: 0.5, far: 30 }}
        environment="none"
        background="#0a0e18"
        antialias={1}
        toneMapping="linear"
        dof={dofProp}
      >
        <Light type="ambient" intensity={1} />
        <Mesh
          geometry="box"
          args={[0.9, 0.9, 0.2]}
          position={[-0.8, 0, 3.0]}
          material={{ color: "#ff4433", unlit: true }}
        />
        <Mesh
          geometry="box"
          args={[3.6, 3.6, 0.2]}
          position={[3.2, 0, -6.0]}
          material={{ color: "#33bbff", unlit: true }}
        />
      </Scene3D>
    </View>
  );
}

mount(() => [
  <Composition key="dof-rack" id="dof-rack" width={240} height={180} fps={30} durationInFrames={4} component={DofRack} />,
  <Composition key="dof-baseline" id="dof-baseline" width={240} height={180} fps={30} durationInFrames={1} component={DofBaseline} />,
]);
