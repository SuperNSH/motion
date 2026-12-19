import { mount, View } from "nsh";
import { Composition, Mesh, Scene3D, useCurrentFrame } from "supermotion";
import studio from "./studio.hdr?url";

type Props = { spin?: boolean; blur?: boolean; rotation?: unknown; blurriness?: unknown; src?: string };

function Backdrop(props: Props) {
  const frame = useCurrentFrame();
  const rotation = props.rotation !== undefined ? Number(props.rotation) : props.spin ? () => frame() * 0.5 : undefined;
  const blurriness = props.blurriness !== undefined ? Number(props.blurriness) : props.blur ? () => frame() / 4 : undefined;
  return (
    <View style={{ width: 240, height: 180, backgroundColor: "#ff00ff" }}>
      <Scene3D
        width={240}
        height={180}
        camera={{ position: [0, 0, 4], target: [0, 0, 0], fov: 40 }}
        environment={{ src: props.src ?? studio }}
        envRotation={0}
        backgroundRotation={rotation}
        backgroundBlurriness={blurriness}
        background="environment"
        toneMapping="linear"
        antialias={1}
      >
        <Mesh geometry="sphere" args={[0.7]} material={{ color: "#ffffff", metalness: 1, roughness: 0.04 }} />
      </Scene3D>
    </View>
  );
}

mount(() => [
  <Composition key="backdrop" id="backdrop" width={240} height={180} fps={30} durationInFrames={1} component={Backdrop} />,
  <Composition key="backdrop-spin" id="backdrop-spin" width={240} height={180} fps={30} durationInFrames={4} component={(props: Props) => <Backdrop {...props} spin />} />,
  <Composition key="backdrop-blur" id="backdrop-blur" width={240} height={180} fps={30} durationInFrames={4} component={(props: Props) => <Backdrop {...props} blur />} />,
]);
