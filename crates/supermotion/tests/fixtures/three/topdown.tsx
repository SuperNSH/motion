import { mount, View } from "nsh";
import { Composition, Light, Mesh, Scene3D } from "supermotion";

function Above() {
  return (
    <View style={{ width: 320, height: 240 }}>
      <Scene3D width={320} height={240} camera={{ position: [0, 4, 0], target: [0, 0, 0] }} environment="none" antialias={1}>
        <Light type="ambient" intensity={1} color="#ffffff" />
        <Mesh geometry="box" material={{ color: "#ff0000", roughness: 0.5 }} />
      </Scene3D>
    </View>
  );
}

mount(() => <Composition id="topdown" width={320} height={240} fps={30} durationInFrames={1} component={Above} />);
