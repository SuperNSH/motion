import { mount, View } from "nsh";
import { Composition, Light, Mesh, Scene3D, useCurrentFrame } from "supermotion";

type Props = {
  mode?: string;
};

function IridescenceReactive() {
  const frame = useCurrentFrame();
  const iridescence = () => (frame() < 1 ? 0.0 : 1.0);
  const thickness = () => (frame() < 2 ? 200 : frame() < 3 ? 400 : 500);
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
        <Light type="directional" intensity={1.8} position={[0.2, 0.4, 4]} />
        <Mesh
          geometry="sphere"
          args={[1.0]}
          material={() => ({
            color: "#d1d1d1",
            metalness: 1.0,
            roughness: 0.16,
            iridescence: iridescence(),
            iridescenceIor: 1.3,
            iridescenceThickness: thickness(),
          })}
        />
      </Scene3D>
    </View>
  );
}

function BaselineAndInvalid(props: Props) {
  const mat =
    props.mode === "explicit-zero"
      ? {
          color: "#d1d1d1",
          metalness: 1.0,
          roughness: 0.16,
          iridescence: 0,
          iridescenceIor: 1.8,
          iridescenceThickness: 520,
        }
      : props.mode === "bad-iridescence"
        ? { iridescence: 2 }
        : props.mode === "bad-ior"
          ? { iridescenceIor: 0.5 }
          : props.mode === "bad-thickness"
            ? { iridescenceThickness: -10 }
            : { color: "#d1d1d1", metalness: 1.0, roughness: 0.16 };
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
        <Light type="directional" intensity={1.8} position={[0.2, 0.4, 4]} />
        <Mesh geometry="sphere" args={[1.0]} material={mat} />
      </Scene3D>
    </View>
  );
}

mount(() => [
  <Composition key="irid" id="irid" width={160} height={160} fps={30} durationInFrames={4} component={IridescenceReactive} />,
  <Composition key="baseline" id="baseline" width={160} height={160} fps={30} durationInFrames={1} component={BaselineAndInvalid} />,
]);
