import { mount, View } from "nsh";
import { Composition, Light, Mesh, Reflector3D, Scene3D, useCurrentFrame } from "supermotion";

type Props = { mode?: string };

function Studio(props: Props) {
  const frame = useCurrentFrame();
  const mode = props.mode ?? "anim";
  if (mode === "bad-width") {
    return (
      <Scene3D width={160} height={120} camera={{ position: [0, 1.5, 5], target: [0, 0, 0] }} environment="none" antialias={1}>
        <Reflector3D width={0} />
      </Scene3D>
    );
  }
  if (mode === "bad-reflectivity") {
    return (
      <Scene3D width={160} height={120} camera={{ position: [0, 1.5, 5], target: [0, 0, 0] }} environment="none" antialias={1}>
        <Reflector3D reflectivity={1.5} />
      </Scene3D>
    );
  }
  const roughness = () => (mode === "anim" ? frame() * 0.15 : 0);
  const reflectivity = () => (mode === "zero" ? 0 : 0.85);
  return (
    <View style={{ width: 160, height: 120, backgroundColor: "#000000" }}>
      <Scene3D
        width={160}
        height={120}
        camera={{ position: [0, 1.5, 5.2], target: [0, 0, 0], fov: 45 }}
        environment="studio"
        antialias={1}
        background="#080a0f"
      >
        <Light type="directional" intensity={2.2} position={[3, 5, 4]} />
        <Light type="ambient" intensity={0.25} />
        <Mesh geometry="box" args={[0.9, 0.7, 0.9]} position={[-0.85, 1.35, 0]} material={{ color: "#ff2020", unlit: true }} />
        <Mesh geometry="box" args={[0.9, 0.7, 0.9]} position={[-0.85, 0.35, 0]} material={{ color: "#2050ff", unlit: true }} />
        <Mesh geometry="box" args={[0.9, 1.2, 0.9]} position={[0.85, 0.65, 0]} material={{ color: "#20e040", unlit: true }} />
        <Mesh geometry="box" args={[0.9, 0.6, 0.9]} position={[0, -0.8, 0]} material={{ color: "#ffe020", unlit: true }} />
        {mode !== "none" ? (
          <Reflector3D width={8} depth={8} reflectivity={reflectivity} fresnel={0.4} roughness={roughness} />
        ) : null}
      </Scene3D>
    </View>
  );
}

mount(() => [
  <Composition key="reflector" id="reflector" width={160} height={120} fps={30} durationInFrames={4} component={Studio} />,
]);
