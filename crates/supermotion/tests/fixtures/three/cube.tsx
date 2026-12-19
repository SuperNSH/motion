import { mount, View } from "nsh";
import { Composition, Light, Mesh, Scene3D } from "supermotion";

type Props = { geometry?: string };

function Cube(props: Props) {
  return (
    <View style={{ width: 320, height: 240 }}>
      <Scene3D width={320} height={240} camera={{ position: [0, 0, 4], target: [0, 0, 0], fov: 40 }} environment="none" antialias={1}>
        <Light type="ambient" intensity={1} color="#ffffff" />
        <Mesh geometry={(props.geometry ?? "box") as "box"} material={{ color: "#ff0000", roughness: 0.5 }} />
      </Scene3D>
    </View>
  );
}

mount(() => <Composition id="cube" width={320} height={240} fps={30} durationInFrames={1} component={Cube} />);
