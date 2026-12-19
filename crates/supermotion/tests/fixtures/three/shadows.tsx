import { mount, View } from "nsh";
import { Composition, composeMatrix, Light, Mesh, Scene3D, useCurrentFrame } from "supermotion";

type Props = { rim?: boolean; second?: boolean; spot?: boolean; bad?: boolean; spin?: boolean };

const flag = (value: boolean | undefined, bad: boolean | undefined) => (bad ? ("nope" as unknown as boolean) : value);

function Shadows(props: Props) {
  const frame = useCurrentFrame();
  const camera = () =>
    props.spin
      ? { position: [Math.sin(frame() * 0.3) * 5.8, 4, Math.cos(frame() * 0.3) * 5.8] as [number, number, number], target: [0, 0.4, 0] as [number, number, number], fov: 45 }
      : { position: [3, 4, 5] as [number, number, number], target: [0, 0.4, 0] as [number, number, number], fov: 45 };

  return (
    <View style={{ width: 240, height: 180, backgroundColor: "#eef1f5" }}>
      <Scene3D width={240} height={180} camera={camera} environment="none" shadows toneMapping="linear" antialias={1}>
        <Light type="directional" position={[3, 5, 0]} intensity={1.4} />
        <Light
          type="directional"
          position={[-4, 5, -2]}
          intensity={1.2}
          color="#ffe6b3"
          shadowMapSize={512}
          shadowSoftness={1.5}
          shadowStrength={0.7}
          castShadow={props.second}
        />
        <Light type="spot" position={[1.5, 4, 0.5]} cone={32} intensity={40} color="#99ccff" shadowMapSize={256} castShadow={props.spot} />
        <Light type="point" position={[0, 1.6, 1.0]} intensity={10} color="#ff9933" shadowSoftness={2} castShadow={flag(props.rim, props.bad)} />
        <Light type="ambient" intensity={0.15} />
        <Mesh geometry="plane" args={[10, 10]} rotation={[-90, 0, 0]} castShadow={false} material={{ shadowCatcher: 0.7 }} />
        <Mesh geometry="box" args={[0.4, 1.6, 0.4]} position={[0, 0.8, 0]} material={{ color: "#ffffff", roughness: 0.6 }} />
        <Mesh
          geometry="box"
          args={[0.6, 0.6, 0.6]}
          instances={{
            matrices: [composeMatrix({ position: [1.6, 0.3, 0] }), composeMatrix({ position: [-1.6, 0.3, 0] })],
            colors: ["#ff0000", "#0000ff"],
          }}
          material={{ color: "#ffffff", metalness: 0.1, roughness: 0.5 }}
        />
        <Mesh geometry="torus" args={[0.5, 0.18]} position={[0.2, 0.18, 1.6]} material={{ color: "#ffffff", metalness: 1, roughness: 0.3 }} />
      </Scene3D>
    </View>
  );
}

mount(() => [
  <Composition key="shadows" id="shadows" width={240} height={180} fps={30} durationInFrames={1} component={Shadows} />,
  <Composition key="shadows-spin" id="shadows-spin" width={240} height={180} fps={30} durationInFrames={4} component={() => <Shadows spin />} />,
]);
