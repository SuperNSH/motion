import { mount, View } from "nsh";
import { Composition, Light, Mesh, Scene3D, turntable, useCurrentFrame } from "supermotion";

function Spin() {
  const frame = useCurrentFrame();
  return (
    <View style={{ width: 320, height: 240 }}>
      <Scene3D width={320} height={240} camera={() => turntable(frame(), 60, { radius: 4 })} environment="none" antialias={1}>
        <Light type="ambient" intensity={1} color="#ffffff" />
        <Mesh geometry="box" args={[1.4, 0.6, 0.6]} material={{ color: "#ff0000", roughness: 0.5 }} />
      </Scene3D>
    </View>
  );
}

mount(() => <Composition id="turntable" width={320} height={240} fps={30} durationInFrames={60} component={Spin} />);
