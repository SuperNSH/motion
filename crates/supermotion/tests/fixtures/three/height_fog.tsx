import { mount, View } from "nsh";
import { Composition, Light, Mesh, Scene3D, turntable, useCurrentFrame, type Fog3D } from "supermotion";

type Props = {
  mode?:
    | "default"
    | "none"
    | "zero-density"
    | "high"
    | "bad-density"
    | "bad-falloff"
    | "bad-falloff-neg"
    | "nan-basey"
    | "nan-density"
    | "nan-falloff";
  spin?: boolean;
};

function HeightFogScene(props: Props) {
  const frame = useCurrentFrame();
  const mode = props.mode ?? "default";
  const high = mode === "high";
  const fog: Fog3D | undefined = (() => {
    switch (mode) {
      case "none":
        return undefined;
      case "zero-density":
        return { type: "height", density: 0, baseY: 0, falloff: 1.2, color: "#ff2222" };
      case "high":
        return { type: "height", density: 0.8, baseY: 0, falloff: 1.2, color: "#ff2222" };
      case "bad-density":
        return { type: "height", density: -0.1, baseY: 0, falloff: 1.2, color: "#ff2222" };
      case "bad-falloff":
        return { type: "height", density: 0.5, baseY: 0, falloff: 0, color: "#ff2222" };
      case "bad-falloff-neg":
        return { type: "height", density: 0.5, baseY: 0, falloff: -0.5, color: "#ff2222" };
      case "nan-basey":
        return { type: "height", density: 0.5, baseY: Number("nope"), falloff: 1.2, color: "#ff2222" };
      case "nan-density":
        return { type: "height", density: Number("nope"), baseY: 0, falloff: 1.2, color: "#ff2222" };
      case "nan-falloff":
        return { type: "height", density: 0.5, baseY: 0, falloff: Number("nope"), color: "#ff2222" };
      default:
        return { type: "height", density: 1.2, baseY: 0, falloff: 1.5, color: "#ff2222" };
    }
  })();

  const wallY = high ? 20 : 3.5;

  return (
    <View style={{ width: 240, height: 180, backgroundColor: "#0a0e18" }}>
      <Scene3D
        width={240}
        height={180}
        camera={() =>
          props.spin
            ? { ...turntable(frame(), 4, { radius: 9, height: 2.5 }), target: [0, 2.5, 0], fov: 45 }
            : { position: [0, high ? 20 : 2.2, 10], target: [0, high ? 20 : 2.5, 0], fov: 45 }
        }
        environment="none"
        background="#0a0e18"
        antialias={1}
        toneMapping="linear"
        fog={fog}
      >
        <Light type="ambient" intensity={0} />
        <Mesh
          geometry="box"
          args={[2.2, 9.0, 0.6]}
          position={[0, wallY, 0]}
          material={{ color: "#000000", emissive: "#1133cc", emissiveIntensity: 1, roughness: 1 }}
        />
        <Mesh
          geometry="plane"
          args={[16, 16]}
          position={[0, -0.5, 0]}
          rotation={[-90, 0, 0]}
          material={{ color: "#000000", emissive: "#1133cc", emissiveIntensity: 1, roughness: 1 }}
        />
      </Scene3D>
    </View>
  );
}

mount(() => [
  <Composition key="height-fog" id="height-fog" width={240} height={180} fps={30} durationInFrames={1} component={HeightFogScene} />,
  <Composition
    key="height-fog-spin"
    id="height-fog-spin"
    width={240}
    height={180}
    fps={30}
    durationInFrames={4}
    component={() => <HeightFogScene spin={true} />}
  />,
]);
