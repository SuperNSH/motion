import { mount, View } from "nsh";
import { Composition, Light, Mesh, Scene3D, useCurrentFrame } from "supermotion";

type Props = { mode?: string };

function SsaoScene(props: Props) {
  const frame = useCurrentFrame();
  const ssao = () => {
    if (props.mode === "off") return null;
    if (props.mode === "bool") return true;
    if (props.mode === "bad-radius") return { radius: 0 };
    if (props.mode === "bad-bias") return { bias: -0.1 };
    return { radius: 0.6, intensity: 0.6 + frame() * 0.4, bias: 0.025 };
  };
  return (
    <View style={{ width: 160, height: 160, backgroundColor: "#0d0d14" }}>
      <Scene3D
        width={160}
        height={160}
        camera={{ position: [0, 1.8, 3.8], target: [0, 0.3, 0], fov: 45 }}
        environment="none"
        antialias={2}
        toneMapping="linear"
        ssao={ssao}
      >
        <Light type="ambient" intensity={0.75} />
        <Light type="directional" position={[2, 5, 4]} intensity={0.5} />
        <Mesh geometry="box" args={[6, 0.1, 6]} position={[0, -0.05, 0]} material={{ color: "#d9d9d9", roughness: 0.9 }} />
        <Mesh geometry="box" args={[1.2, 1.2, 1.2]} position={[0, 0.6, 0]} material={{ color: "#d9d9d9", roughness: 0.9 }} />
      </Scene3D>
    </View>
  );
}

mount(() => [
  <Composition key="ssao" id="ssao" width={160} height={160} fps={30} durationInFrames={4} component={SsaoScene} />,
]);
