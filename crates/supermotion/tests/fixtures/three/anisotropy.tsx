import { mount, View } from "nsh";
import { Composition, Light, Mesh, Scene3D, useCurrentFrame } from "supermotion";

type Props = {
  mode?: string;
};

function AnisotropyReactive() {
  const frame = useCurrentFrame();
  const anisotropy = () => (frame() < 1 ? 0.0 : 0.85);
  const rotation = () => (frame() < 2 ? 0.0 : frame() < 3 ? Math.PI / 2 : Math.PI / 4);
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
        <Light type="directional" intensity={2.5} position={[0, 0, 4]} />
        <Mesh
          geometry="sphere"
          args={[1.0]}
          material={() => ({
            color: "#d9dce0",
            metalness: 1.0,
            roughness: 0.25,
            anisotropy: anisotropy(),
            anisotropyRotation: rotation(),
          })}
        />
      </Scene3D>
    </View>
  );
}

function BaselineAndInvalid(props: Props) {
  const mat =
    props.mode === "explicit-zero"
      ? { color: "#d9dce0", metalness: 1.0, roughness: 0.25, anisotropy: 0, anisotropyRotation: 1.2 }
      : props.mode === "bad-aniso-high"
        ? { anisotropy: 1.5 }
        : props.mode === "bad-aniso-neg"
          ? { anisotropy: -0.1 }
          : { color: "#d9dce0", metalness: 1.0, roughness: 0.25 };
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
  <Composition key="brushed" id="brushed" width={160} height={160} fps={30} durationInFrames={4} component={AnisotropyReactive} />,
  <Composition key="baseline" id="baseline" width={160} height={160} fps={30} durationInFrames={1} component={BaselineAndInvalid} />,
]);
