import { mount, View } from "nsh";
import { Composition, Light, Mesh, Scene3D, useCurrentFrame, useVideoConfig } from "supermotion";

type Props = { by?: "index"; loop?: boolean };

function Blinker(props: Props) {
  const frame = useCurrentFrame();
  const fps = useVideoConfig().fps;
  const animation = props.by === "index" ? 0 : "Blink";
  return (
    <View style={{ width: 320, height: 240, backgroundColor: "#000000" }}>
      <Scene3D width={320} height={240} camera={{ position: [0, 0, 4], target: [0, 0, 0], fov: 40 }} environment="none" antialias={1}>
        <Light type="ambient" intensity={0.2} color="#ffffff" />
        <Light type="directional" intensity={1.2} position={[2, 2, 3]} />
        <Mesh src="morph.gltf" animation={animation} animationTime={() => frame() / fps} animationLoop={props.loop} />
      </Scene3D>
    </View>
  );
}

function Still(props: { src: string }) {
  return (
    <View style={{ width: 320, height: 240, backgroundColor: "#000000" }}>
      <Scene3D width={320} height={240} camera={{ position: [0, 0, 4], target: [0, 0, 0], fov: 40 }} environment="none" antialias={1}>
        <Light type="ambient" intensity={0.2} color="#ffffff" />
        <Light type="directional" intensity={1.2} position={[2, 2, 3]} />
        <Mesh src={props.src} />
      </Scene3D>
    </View>
  );
}

mount(() => [
  <Composition key="morph" id="morph" width={320} height={240} fps={2} durationInFrames={4} component={Blinker} />,
  <Composition key="morph-index" id="morph-index" width={320} height={240} fps={2} durationInFrames={4} component={() => <Blinker by="index" />} />,
  <Composition key="morph-hold" id="morph-hold" width={320} height={240} fps={2} durationInFrames={4} component={() => <Blinker loop={false} />} />,
  <Composition key="morph-still" id="morph-still" width={320} height={240} fps={2} durationInFrames={1} component={() => <Still src="morph.gltf" />} />,
  <Composition key="morph-mesh-weights" id="morph-mesh-weights" width={320} height={240} fps={2} durationInFrames={1} component={() => <Still src="mesh-weights.gltf" />} />,
  <Composition key="morph-broken" id="morph-broken" width={320} height={240} fps={2} durationInFrames={1} component={() => <Still src="broken-weights.gltf" />} />,
]);
