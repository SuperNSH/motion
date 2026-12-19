import { mount, View } from "nsh";
import { Composition, Light, Mesh, Scene3D, interpolate, useCurrentFrame } from "supermotion";

type Props = { useNull?: boolean; bad?: string };

function ClipCutaway(props: Props) {
  const frame = useCurrentFrame();
  const cutY = () => interpolate(frame(), [0, 3], [-0.4, 0.6], { extrapolateRight: "clamp" });

  const mat = () => {
    if (props.bad === "zero") return { color: "#e63946", clipPlane: [0, 0, 0, 1] as [number, number, number, number] };
    if (props.bad === "nan") return { color: "#e63946", clipPlane: [0, Number("nope"), 0, 0] as [number, number, number, number] };
    if (props.useNull === true) return { color: "#e63946", roughness: 0.4, clipPlane: null };
    if (props.useNull === false) return { color: "#e63946", roughness: 0.4 };
    return {
      color: "#e63946",
      roughness: 0.4,
      doubleSided: true,
      clipPlane: [0, -1, 0, cutY()] as [number, number, number, number],
    };
  };

  return (
    <View style={{ width: 240, height: 180, backgroundColor: "#101828" }}>
      <Scene3D
        width={240}
        height={180}
        camera={{ position: [0, 1.4, 3.6], target: [0, -0.1, 0], fov: 42 }}
        environment="studio"
        shadows
        antialias={1}
      >
        <Light type="directional" position={[2.5, 4.5, 2.5]} intensity={2} />
        <Mesh geometry="sphere" args={[0.85]} material={mat} />
        <Mesh geometry="plane" args={[8, 8]} rotation={[-90, 0, 0]} position={[0, -0.9, 0]} castShadow={false} material={{ shadowCatcher: 0.7 }} />
      </Scene3D>
    </View>
  );
}

mount(() => [
  <Composition key="clip-spin" id="clip-spin" width={240} height={180} fps={30} durationInFrames={4} component={ClipCutaway} />,
  <Composition key="clip-baseline" id="clip-baseline" width={240} height={180} fps={30} durationInFrames={1} component={ClipCutaway} />,
]);
