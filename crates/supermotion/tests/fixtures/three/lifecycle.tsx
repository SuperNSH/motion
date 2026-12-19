import { mount, View } from "nsh";
import { Composition, Light, Mesh, Scene3D, Sequence } from "supermotion";

function Lifecycle() {
  return (
    <View style={{ width: 320, height: 240 }}>
      <Scene3D width={320} height={240} camera={{ position: [0, 0, 4], target: [0, 0, 0], fov: 40 }} environment="none" antialias={1}>
        <Light type="ambient" intensity={1} color="#ffffff" />
        <Sequence from={0} durationInFrames={3}>
          <Mesh geometry="sphere" args={[0.4]} position={[-1, 0, 0]} material={{ color: "#00ff00" }} />
        </Sequence>
        <Sequence from={3} durationInFrames={30}>
          <Mesh geometry="box" material={{ color: "#ff0000", roughness: 0.5 }} />
        </Sequence>
      </Scene3D>
    </View>
  );
}

mount(() => <Composition id="lifecycle" width={320} height={240} fps={30} durationInFrames={60} component={Lifecycle} />);
