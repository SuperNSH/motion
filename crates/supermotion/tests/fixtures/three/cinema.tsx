import { mount, View } from "nsh";
import {
  Composition,
  CustomMesh3D,
  Extrude3D,
  Lathe3D,
  Light,
  Mesh,
  Polygon3D,
  Ring3D,
  Scene3D,
  Tube3D,
  composeMatrix,
  pixelSize,
  svgTexture,
  useCurrentFrame,
} from "supermotion";

function Cinema(props: { spin?: boolean }) {
  const frame = useCurrentFrame();
  const camera = () => {
    const yaw = props.spin ? frame() * 0.12 : 0;
    return {
      position: [Math.sin(yaw) * 4.8, 1.4, Math.cos(yaw) * 4.8] as [number, number, number],
      target: [0, 0.1, 0] as [number, number, number],
      fov: 45,
    };
  };

  const checkerSvg = `<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32" viewBox="0 0 32 32"><rect width="16" height="16" fill="#ef4444"/><rect x="16" width="16" height="16" fill="#3b82f6"/><rect y="16" width="16" height="16" fill="#22c55e"/><rect x="16" y="16" width="16" height="16" fill="#eab308"/></svg>`;
  const normalSvg = `<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><rect width="16" height="16" fill="rgb(128,128,255)"/><rect x="4" y="4" width="8" height="8" fill="rgb(168,128,220)"/></svg>`;
  const roughSvg = `<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><rect width="16" height="16" fill="rgb(0,120,200)"/></svg>`;
  const aoSvg = `<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><rect width="16" height="16" fill="rgb(220,220,220)"/></svg>`;

  const projectedPx = () => Math.round(pixelSize(camera(), [0, 0, 0], 1, 180));

  return (
    <View style={{ width: 240, height: 180, backgroundColor: "#0a0c12" }}>
      <Scene3D
        width={240}
        height={180}
        camera={camera}
        background="#0b0e16"
        environment="studio"
        envIntensity={0.5}
        shadows
        toneMapping="linear"
        antialias={1}
      >
        <Light
          type="directional"
          position={[3, 5, 3]}
          intensity={2.0}
          shadowMapSize={512}
          shadowSoftness={1.5}
          shadowStrength={0.7}
          shadowBounds={5}
        />
        <Light type="hemisphere" color="#93c5fd" groundColor="#422006" intensity={0.6} />

        <Mesh
          geometry="box"
          args={[6, 0.1, 6]}
          position={[0, -0.55, 0]}
          castShadow={false}
          material={{ color: "#334155", roughness: 0.85 }}
        />

        <Lathe3D
          points={[
            [0.18, -0.4],
            [0.42, 0.0],
            [0.2, 0.45],
          ]}
          segments={20}
          colors={["#ef4444", "#22c55e", "#3b82f6"]}
          position={[-1.4, 0.0, 0.0]}
          material={{ color: "#ffffff", roughness: 0.4 }}
        />

        <Tube3D
          path={[
            [-0.7, -0.35, 0.3],
            [-0.4, 0.35, 0.0],
            [-0.1, -0.1, -0.2],
          ]}
          radius={0.1}
          radialSegments={12}
          material={{ color: "#f59e0b", metalness: 0.8, roughness: 0.25 }}
        />

        <Ring3D
          innerRadius={0.22}
          outerRadius={0.44}
          segments={24}
          position={[0.45, 0.55, 0.0]}
          material={{
            color: "#ffffff",
            map: svgTexture(checkerSvg, 32, 32, { repeat: [2, 2] }),
            emissiveMap: svgTexture(checkerSvg, 32, 32),
            emissiveIntensity: 0.25,
            normalMap: svgTexture(normalSvg, 16, 16),
            metalRoughMap: svgTexture(roughSvg, 16, 16),
            aoMap: svgTexture(aoSvg, 16, 16),
            doubleSided: true,
          }}
        />

        <Polygon3D
          points={[
            [-0.3, -0.25],
            [0.3, -0.25],
            [0.0, 0.35],
          ]}
          position={[1.35, 0.45, 0.0]}
          material={{ color: "#10b981", unlit: true, doubleSided: true }}
        />

        <Extrude3D
          contours={[
            [
              [-0.28, -0.28],
              [0.28, -0.28],
              [0.28, 0.28],
              [-0.28, 0.28],
            ],
          ]}
          depth={0.25}
          bevelSize={0.05}
          bevelSegments={2}
          position={[1.35, -0.2, 0.3]}
          material={{ color: "#c084fc", roughness: 0.35 }}
        />

        <CustomMesh3D
          positions={[
            [-0.3, -0.25, 0],
            [0.3, -0.25, 0],
            [0, 0.3, 0],
          ]}
          colors={["#ff3333", "#33ff33", "#3366ff"]}
          position={[0.45, -0.2, 0.5]}
          material={{ color: "#ffffff", unlit: true, doubleSided: true }}
        />

        <Mesh
          geometry="box"
          args={[0.25, 0.25, 0.25]}
          instances={{
            matrices: [
              composeMatrix({ position: [-0.4, -0.3, 1.0] }),
              composeMatrix({ position: [0.0, -0.3, 1.0], rotation: [0, 35, 0] }),
              composeMatrix({ position: [0.4, -0.3, 1.0] }),
            ],
            colors: ["#f43f5e", "#06b6d4", "#a855f7"],
          }}
          material={{ color: "#ffffff", roughness: 0.45 }}
        />

        <Mesh
          geometry="plane"
          args={[0.9, 0.9]}
          position={[0.0, 0.2, 1.1]}
          castShadow={false}
          receiveShadow={false}
          material={{ color: "#38bdf8", opacity: 0.4, unlit: true, blending: "additive" }}
        />
      </Scene3D>
      <View
        style={{
          position: "absolute",
          left: 4,
          top: 4,
          width: 4,
          height: projectedPx(),
          backgroundColor: "#00ff88",
        }}
      />
    </View>
  );
}

mount(() => [
  <Composition key="cinema" id="cinema" width={240} height={180} fps={30} durationInFrames={1} component={Cinema} />,
  <Composition
    key="cinema-spin"
    id="cinema-spin"
    width={240}
    height={180}
    fps={30}
    durationInFrames={4}
    component={() => <Cinema spin={true} />}
  />,
]);
