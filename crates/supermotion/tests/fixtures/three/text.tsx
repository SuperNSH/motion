import { mount, View } from "nsh";
import { Composition, Light, Scene3D, Text3D } from "supermotion";

type Props = { font?: string };

function Title(props: Props) {
  return (
    <View style={{ width: 320, height: 240 }}>
      <Scene3D width={320} height={240} camera={{ position: [0, 0, 4], target: [0, 0, 0], fov: 40 }} environment="none" antialias={1}>
        <Light type="ambient" intensity={1} color="#ffffff" />
        <Text3D size={1.2} depth={0.3} fontFamily={props.font ?? "Inter"} fontWeight={700} material={{ color: "#ff0000", roughness: 0.5 }}>
          L
        </Text3D>
      </Scene3D>
    </View>
  );
}

mount(() => <Composition id="text" width={320} height={240} fps={30} durationInFrames={1} component={Title} />);
