import { mount, View } from "nsh";
import { Composition, Light, Mesh, Scene3D, Text3D } from "supermotion";

function Title() {
  return (
    <View style={{ width: 320, height: 240 }}>
      <Scene3D width={320} height={240} camera={{ position: [0, 0, 4], target: [0, 0, 0], fov: 40 }} environment="none" antialias={1}>
        <Light type="ambient" intensity={1} color="#ffffff" />
        <Mesh geometry="box" args={[1, 1, 1]} material={{ color: "#ff0000", metalness: Number("nope") }} />
      </Scene3D>
    </View>
  );
}

mount(() => <Composition id="material" width={320} height={240} fps={30} durationInFrames={1} component={Title} />);
