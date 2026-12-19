import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, Light, Mesh, Scene3D, Text3D, useCurrentFrame } from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 120;

function Stage() {
  const frame = useCurrentFrame();
  const orbit = () => (frame() / DURATION) * Math.PI * 0.6 - 0.3;
  return (
    <Scene3D
      width={WIDTH}
      height={HEIGHT}
      camera={() => ({
        position: [Math.sin(orbit()) * 6.2, 2.1, Math.cos(orbit()) * 6.2],
        target: [0, 0.2, 0],
        fov: 42,
      })}
      environment="studio"
      background="#0b1020"
      shadows
      antialias={2}
    >
      <Light type="directional" position={[3, 6, 4]} intensity={2.4} color="#ffffff" />
      <Light type="point" position={[-2.5, 1.8, 2]} intensity={4} color="#ff9a5c" />
      <Light type="ambient" intensity={0.08} color="#ffffff" />
      <Mesh geometry="box" args={[9, 0.12, 9]} position={[0, -0.7, 0]} material={{ color: "#c9ccd6", roughness: 0.85 }} />
      <Mesh
        geometry="sphere"
        args={[0.62]}
        position={[-1.9, 0, 0.4]}
        material={{ color: "#f2553f", roughness: 0.3, metalness: 0 }}
      />
      <Mesh
        geometry="sphere"
        args={[0.62]}
        position={[1.9, 0, 0.4]}
        material={{ color: "#d4d8e0", roughness: 0.18, metalness: 1 }}
      />
      <Mesh
        geometry="torus"
        args={[0.62, 0.22]}
        position={[0, 0.25, -0.6]}
        rotation={() => [frame() * 3, frame() * 2, 0]}
        material={{ color: "#f2cc66", metalness: 1, roughness: 0.25 }}
      />
      <Mesh
        geometry="icosahedron"
        args={[0.45, 1]}
        position={[0.9, -0.2, 1.5]}
        rotation={() => [0, frame() * 4, frame() * 1.5]}
        material={{ color: "#5b8cff", roughness: 0.45, metalness: 0.2 }}
      />
      <Mesh
        geometry="capsule"
        args={[0.25, 0.7]}
        position={[-0.8, -0.15, 1.6]}
        rotation={() => [0, 0, frame() * 2]}
        material={{ color: "#33e680", roughness: 0.6 }}
      />
      <Text3D
        size={0.7}
        depth={0.22}
        align="center"
        position={[0, 1.55, -0.9]}
        rotation={() => [0, Math.sin(frame() / 18) * 14, 0]}
        fontWeight={800}
        material={{ color: "#e2e8f0", metalness: 0.6, roughness: 0.3 }}
      >
        SUPER MOTION
      </Text3D>
    </Scene3D>
  );
}

function ThreeScene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1020" }}>
      <Stage />
      <View style={{ position: "absolute", left: 80, bottom: 64 }}>
        <Text style={{ color: "#94a3b8", fontSize: 30, fontWeight: 600 }}>
          {() => `PBR · PCF shadows · 4x MSAA · frame ${String(frame()).padStart(3, "0")}`}
        </Text>
      </View>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="three3d" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} component={ThreeScene} />
));
