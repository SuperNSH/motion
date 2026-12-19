import { mount, View } from "nsh";
import { Composition, Light, Mesh, Scene3D, turntable, useCurrentFrame } from "supermotion";

type Props = { toneMapping?: string; shadows?: boolean; spin?: boolean };

function Look(props: Props) {
  const frame = useCurrentFrame();
  return (
    <View style={{ width: 320, height: 240, backgroundColor: "#ffffff" }}>
      <Scene3D
        width={320}
        height={240}
        camera={() => (props.spin ? { ...turntable(frame(), 8, { radius: 4, height: 3 }), fov: 45 } : { position: [0, 4, 0.01], target: [0, 0, 0], fov: 45 })}
        environment="none"
        antialias={1}
        shadows={props.shadows ?? true}
        toneMapping={(props.toneMapping ?? "linear") as "linear"}
        exposure={1}
        fog={{ type: "linear", near: 50, far: 60, color: "#ffffff" }}
        bloom={{ threshold: 4, intensity: 0.5, radius: 0.02 }}
      >
        <Light type="directional" position={[3, 5, 0]} intensity={2} />
        <Mesh geometry="sphere" args={[0.5]} position={[0, 1, 0]} receiveShadow={false} material={{ color: "#000000", emissive: "#ff6633", emissiveIntensity: 1, roughness: 1 }} />
        <Mesh geometry="plane" args={[8, 8]} rotation={[-90, 0, 0]} castShadow={false} material={{ shadowCatcher: 0.8 }} />
      </Scene3D>
    </View>
  );
}

mount(() => [
  <Composition key="look" id="look" width={320} height={240} fps={30} durationInFrames={1} component={Look} />,
  <Composition key="look-spin" id="look-spin" width={320} height={240} fps={30} durationInFrames={8} component={() => <Look spin={true} />} />,
]);
