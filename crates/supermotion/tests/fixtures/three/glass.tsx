import { mount, View } from "nsh";
import { Composition, Mesh, Scene3D, svgTexture, useCurrentFrame } from "supermotion";

type Props = { ior?: number; roughness?: number; spin?: boolean; clear?: boolean; unlitEnv?: boolean };

const STRIPES = svgTexture(
  "<svg xmlns='http://www.w3.org/2000/svg' width='64' height='8'><defs><pattern id='s' width='4' height='8' patternUnits='userSpaceOnUse'><rect width='4' height='8' fill='#ffffff'/><rect x='2' width='2' height='8' fill='#000000'/></pattern></defs><rect width='64' height='8' fill='url(#s)'/></svg>",
  64,
  8,
);

function Glass(props: Props) {
  const frame = useCurrentFrame();
  return (
    <View style={{ width: 240, height: 180, backgroundColor: "#ff00ff" }}>
      <Scene3D
        width={240}
        height={180}
        camera={{ position: [0, 0, 4], target: [0, 0, 0], fov: 45 }}
        environment={props.unlitEnv ? "none" : "studio"}
        antialias={1}
        background={props.clear ? null : "#203040"}
      >
        <Mesh geometry="plane" args={[6, 4]} position={[0, 0, -2]} rotation={[0, props.spin ? frame() * 4 : 0, 0]} material={{ unlit: true, map: STRIPES }} />
        <Mesh
          geometry="sphere"
          args={[0.9]}
          material={{ transmission: 1, ior: props.ior ?? 1.5, thickness: 0.4, roughness: props.roughness ?? 0, attenuationColor: "#30ff90", attenuationDistance: 0.8, clearcoat: 0.4 }}
        />
      </Scene3D>
    </View>
  );
}

mount(() => [
  <Composition key="glass" id="glass" width={240} height={180} fps={30} durationInFrames={1} component={Glass} />,
  <Composition key="glass-spin" id="glass-spin" width={240} height={180} fps={30} durationInFrames={4} component={() => <Glass spin />} />,
]);
