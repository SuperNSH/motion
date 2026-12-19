import { mount, View } from "nsh";
import { Composition, Light, Mesh, Scene3D, Text3D, useCurrentFrame } from "supermotion";

function Stage() {
  const frame = useCurrentFrame();
  return (
    <View style={{ width: 320, height: 240 }}>
      <Scene3D
        width={320}
        height={240}
        camera={{ position: [0.4, 1.2, 4.6], target: [0, -0.1, 0], fov: 45 }}
        environment="studio"
        background="#0b1020"
        shadows
        antialias={2}
      >
        <Light type="directional" position={[2, 4, 3]} intensity={2.2} color="#ffffff" />
        <Light type="spot" position={[0, 3, 1]} cone={28} intensity={6} color="#9ccfff" />
        <Light type="ambient" intensity={0.08} color="#ffffff" />
        <Mesh geometry="sphere" args={[0.6]} position={[-0.9, 0, 0]} material={{ color: "#f2553f", roughness: 0.35 }} />
        <Mesh
          geometry="torus"
          args={[0.5, 0.18]}
          position={[0.9, 0.05, -0.2]}
          rotation={() => [frame() * 9, frame() * 6, 0]}
          material={{ color: "#f2cc66", metalness: 1, roughness: 0.25 }}
        />
        <Mesh geometry="box" args={[5, 0.1, 5]} position={[0, -0.65, 0]} material={{ color: "#cccccf", roughness: 0.8 }} />
        <Text3D size={0.6} depth={0.15} position={[-0.6, 0.75, -0.6]} fontWeight={700} material={{ color: "#33e680" }}>
          GPU
        </Text3D>
      </Scene3D>
    </View>
  );
}

mount(() => <Composition id="gpu-3d" width={320} height={240} fps={30} durationInFrames={8} component={Stage} />);
