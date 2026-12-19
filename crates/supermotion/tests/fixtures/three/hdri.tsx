import { mount, View } from "nsh";
import { Composition, Mesh, Scene3D, useCurrentFrame } from "supermotion";
import studio from "./studio.hdr?url";

type Props = { spin?: boolean; clear?: boolean; src?: string };

function Hdri(props: Props) {
  const frame = useCurrentFrame();
  return (
    <View style={{ width: 240, height: 180, backgroundColor: "#ff00ff" }}>
      <Scene3D
        width={240}
        height={180}
        camera={{ position: [0, 0.8, 4.2], target: [0, -0.1, 0], fov: 40 }}
        environment={{ src: props.src ?? studio }}
        envRotation={props.spin ? frame() * 0.4 : 0}
        background={props.clear ? null : "environment"}
        antialias={1}
      >
        <Mesh geometry="sphere" args={[0.7]} position={[-1.0, 0, 0]} material={{ color: "#ffffff", metalness: 1, roughness: 0.08 }} />
        <Mesh geometry="sphere" args={[0.7]} position={[0, 0, 0]} material={{ color: "#c0c8d0", metalness: 1, roughness: 0.45 }} />
        <Mesh geometry="sphere" args={[0.7]} position={[1.0, 0, 0]} material={{ color: "#e8e0d0", roughness: 0.9 }} />
      </Scene3D>
    </View>
  );
}

mount(() => [
  <Composition key="hdri" id="hdri" width={240} height={180} fps={30} durationInFrames={1} component={Hdri} />,
  <Composition key="hdri-spin" id="hdri-spin" width={240} height={180} fps={30} durationInFrames={4} component={() => <Hdri spin />} />,
]);
