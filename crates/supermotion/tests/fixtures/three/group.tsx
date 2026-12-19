import { mount, View } from "nsh";
import { Composition, Group3D, Light, Mesh, Scene3D } from "supermotion";

function Offset() {
  return (
    <View style={{ width: 320, height: 240 }}>
      <Scene3D width={320} height={240} camera={{ position: [0, 0, 4], target: [0, 0, 0], fov: 40 }} environment="none" antialias={1}>
        <Light type="ambient" intensity={1} color="#ffffff" />
        <Group3D position={[1, 0, 0]}>
          <Mesh geometry="box" material={{ color: "#ff0000", roughness: 0.5 }} />
        </Group3D>
      </Scene3D>
    </View>
  );
}

mount(() => <Composition id="group" width={320} height={240} fps={30} durationInFrames={1} component={Offset} />);
