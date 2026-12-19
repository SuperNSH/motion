import { mount, View } from "nsh";
import { Composition, Light, Mesh, Scene3D, useCurrentFrame } from "supermotion";

type Props = {
  mode?: string;
  sheen?: number;
  sheenRoughness?: number;
  toonSteps?: number;
};

function VelvetReactive() {
  const frame = useCurrentFrame();
  const sheen = () => (frame() < 2 ? 0.0 : 1.0);
  const roughness = () => (frame() < 3 ? 0.4 : 0.85);
  return (
    <View style={{ width: 160, height: 160, backgroundColor: "#000000" }}>
      <Scene3D
        width={160}
        height={160}
        camera={{ position: [0, 0, 4], target: [0, 0, 0], fov: 45 }}
        environment="studio"
        background="#000000"
        antialias={1}
      >
        <Light type="directional" intensity={2.0} position={[0, 0.2, 4]} />
        <Light type="ambient" intensity={0.35} />
        <Mesh
          geometry="sphere"
          args={[1.0]}
          material={() => ({
            color: "#2e3342",
            roughness: 0.75,
            sheen: sheen(),
            sheenColor: "#ff66cc",
            sheenRoughness: roughness(),
          })}
        />
      </Scene3D>
    </View>
  );
}

function ToonReactive() {
  const frame = useCurrentFrame();
  const steps = () => (frame() < 2 ? 0 : 3);
  return (
    <View style={{ width: 160, height: 160, backgroundColor: "#000000" }}>
      <Scene3D
        width={160}
        height={160}
        camera={{ position: [0, 0, 4], target: [0, 0, 0], fov: 45 }}
        environment="none"
        background="#000000"
        toneMapping="linear"
        antialias={1}
      >
        <Light type="directional" intensity={2.2} position={[1.8, 1.0, 3.0]} />
        <Mesh
          geometry="sphere"
          args={[1.0]}
          material={() => ({
            color: "#d9d9d4",
            roughness: 0.85,
            toonSteps: steps(),
          })}
        />
      </Scene3D>
    </View>
  );
}

function BaselineAndInvalid(props: Props) {
  const mat =
    props.mode === "explicit-zero"
      ? { color: "#4a6fa5", roughness: 0.6, sheen: 0, sheenColor: "#ff66cc", sheenRoughness: 0.4, toonSteps: 0 }
      : props.mode === "bad-sheen"
        ? { sheen: 2 }
        : props.mode === "bad-sheen-roughness"
          ? { sheenRoughness: -0.1 }
          : props.mode === "bad-toon-one"
            ? { toonSteps: 1 }
            : props.mode === "bad-toon-high"
              ? { toonSteps: 99 }
              : { color: "#4a6fa5", roughness: 0.6 };
  return (
    <View style={{ width: 160, height: 160, backgroundColor: "#000000" }}>
      <Scene3D
        width={160}
        height={160}
        camera={{ position: [0, 0, 4], target: [0, 0, 0], fov: 45 }}
        environment="studio"
        background="#000000"
        antialias={1}
      >
        <Light type="directional" intensity={2.0} position={[2, 3, 4]} />
        <Mesh geometry="sphere" args={[0.9]} material={mat} />
      </Scene3D>
    </View>
  );
}

mount(() => [
  <Composition key="velvet" id="velvet" width={160} height={160} fps={30} durationInFrames={4} component={VelvetReactive} />,
  <Composition key="toon" id="toon" width={160} height={160} fps={30} durationInFrames={4} component={ToonReactive} />,
  <Composition key="baseline" id="baseline" width={160} height={160} fps={30} durationInFrames={1} component={BaselineAndInvalid} />,
]);
