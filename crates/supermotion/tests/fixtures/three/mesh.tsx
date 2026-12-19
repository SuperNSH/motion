import { mount, View } from "nsh";
import { Composition, Light, Mesh, Scene3D } from "supermotion";

type Props = { x?: string; src?: string };

function Piece(props: Props) {
  const x = Number(props.x ?? "0");
  return (
    <View style={{ width: 320, height: 240 }}>
      <Scene3D width={320} height={240} camera={{ position: [0, 0, 4], target: [0, 0, 0], fov: 40 }} environment="none" antialias={1}>
        <Light type="ambient" intensity={1} color="#ffffff" />
        {props.src === undefined ? (
          <Mesh geometry="box" position={[x, 0, 0]} material={{ color: "#ff0000" }} />
        ) : (
          <Mesh src={props.src} />
        )}
      </Scene3D>
    </View>
  );
}

mount(() => <Composition id="mesh" width={320} height={240} fps={30} durationInFrames={1} component={Piece} />);
