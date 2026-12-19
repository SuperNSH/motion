import { mount, View } from "nsh";
import { Composition, Light, Mesh, Scene3D, useCurrentFrame } from "supermotion";

function Extended() {
  const frame = useCurrentFrame();
  return (
    <View style={{ width: 320, height: 180, backgroundColor: "#0a0d14" }}>
      <Scene3D
        width={320}
        height={180}
        camera={{ position: [0, 0.4, 3.6], target: [0, 0, 0], fov: 40 }}
        environment="studio"
        antialias={1}
      >
        <Light type="ambient" intensity={0.2} color="#ffffff" />
        <Light type="directional" intensity={2.5} position={[2, 2, 3]} />
        <Mesh src="gltf_exts.gltf" rotation={() => [0, frame() * 6, 0]} />
      </Scene3D>
    </View>
  );
}

mount(() => [
  <Composition key="exts" id="exts" width={320} height={180} fps={30} durationInFrames={4} component={Extended} />,
]);
