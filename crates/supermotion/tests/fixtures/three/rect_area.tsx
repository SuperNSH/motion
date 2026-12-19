import { mount, View } from "nsh";
import { Composition, Light, Mesh, Scene3D, useCurrentFrame } from "supermotion";

type Props = { bad?: string };

function RectSpin() {
  const frame = useCurrentFrame();
  const isWide = () => frame() < 2;
  const width = () => (isWide() ? 4.0 : 0.4);
  const height = () => (isWide() ? 0.4 : 4.0);
  const position = (): [number, number, number] => {
    const f = frame();
    if (f === 1) return [0.4, 0.2, 3.0];
    if (f === 3) return [-0.4, -0.2, 3.0];
    return [0, 0, 3.0];
  };

  return (
    <View style={{ width: 240, height: 180, backgroundColor: "#000000" }}>
      <Scene3D
        width={240}
        height={180}
        camera={{ position: [0, 0, 4.0], target: [0, 0, 0], fov: 45 }}
        environment="none"
        background="#000000"
        antialias={1}
      >
        <Light type="rectArea" intensity={2.0} color="#ffffff" position={position} target={() => [0, 0, 0]} width={width} height={height} />
        <Mesh geometry="sphere" args={[1.05]} position={[-0.55, 0, 0]} material={{ color: "#ffffff", metalness: 1.0, roughness: 0.12 }} />
        <Mesh geometry="sphere" args={[0.75]} position={[0.95, 0, 0]} material={{ color: "#38bdf8", metalness: 0.0, roughness: 0.7, clearcoat: 1.0, clearcoatRoughness: 0.06 }} />
      </Scene3D>
    </View>
  );
}

function RectBack() {
  return (
    <View style={{ width: 160, height: 120, backgroundColor: "#000000" }}>
      <Scene3D
        width={160}
        height={120}
        camera={{ position: [0, 0, 4.0], target: [0, 0, 0], fov: 45 }}
        environment="none"
        background="#000000"
        antialias={1}
      >
        <Light type="rectArea" intensity={6.0} position={[0, 0, 2.0]} target={[0, 0, 5.0]} width={4.0} height={4.0} />
        <Mesh geometry="sphere" args={[1.0]} material={{ color: "#ffffff", metalness: 0.0, roughness: 0.5 }} />
      </Scene3D>
    </View>
  );
}

function RectInvalid(props: Props) {
  const width = props.bad === "width" ? 0 : props.bad === "nanWidth" ? Number("nope") : 2;
  const height = props.bad === "height" ? -1 : 2;
  const target: [number, number, number] = props.bad === "target" ? [0, 0, 3] : [0, 0, 0];
  return (
    <View style={{ width: 160, height: 120, backgroundColor: "#000000" }}>
      <Scene3D
        width={160}
        height={120}
        camera={{ position: [0, 0, 4.0], target: [0, 0, 0], fov: 45 }}
        environment="none"
        antialias={1}
      >
        <Light type="rectArea" intensity={2.0} position={[0, 0, 3]} target={target} width={width} height={height} />
        <Mesh geometry="sphere" args={[1.0]} />
      </Scene3D>
    </View>
  );
}

mount(() => [
  <Composition key="rect-spin" id="rect-spin" width={240} height={180} fps={30} durationInFrames={4} component={RectSpin} />,
  <Composition key="rect-back" id="rect-back" width={160} height={120} fps={30} durationInFrames={1} component={RectBack} />,
  <Composition key="rect-invalid" id="rect-invalid" width={160} height={120} fps={30} durationInFrames={1} component={RectInvalid} />,
]);
