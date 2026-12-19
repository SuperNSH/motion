import { mount, View } from "nsh";
import { Composition, Light, Mesh, Scene3D, useCurrentFrame, useVideoConfig } from "supermotion";

type Props = { by?: "index"; loop?: boolean; animation?: string | number; time?: "nan" };

function Slider(props: Props) {
  const frame = useCurrentFrame();
  const fps = useVideoConfig().fps;
  const animation = props.by === "index" ? 0 : (props.animation ?? "Slide");
  const animationTime = () => (props.time === "nan" ? NaN : frame() / fps);
  return (
    <View style={{ width: 320, height: 240, backgroundColor: "#000000" }}>
      <Scene3D width={320} height={240} camera={{ position: [0, 0, 4], target: [0, 0, 0], fov: 40 }} environment="none" antialias={1}>
        <Light type="ambient" intensity={1} color="#ffffff" />
        <Mesh src="slider.gltf" animation={animation} animationTime={animationTime} animationLoop={props.loop} />
      </Scene3D>
    </View>
  );
}

function Untimed() {
  return (
    <View style={{ width: 320, height: 240, backgroundColor: "#000000" }}>
      <Scene3D width={320} height={240} camera={{ position: [0, 0, 4], target: [0, 0, 0], fov: 40 }} environment="none" antialias={1}>
        <Light type="ambient" intensity={1} color="#ffffff" />
        <Mesh src="slider.gltf" animation="Slide" />
      </Scene3D>
    </View>
  );
}

mount(() => [
  <Composition key="slider" id="slider" width={320} height={240} fps={2} durationInFrames={4} component={Slider} />,
  <Composition key="slider-index" id="slider-index" width={320} height={240} fps={2} durationInFrames={4} component={() => <Slider by="index" />} />,
  <Composition key="slider-hold" id="slider-hold" width={320} height={240} fps={2} durationInFrames={4} component={() => <Slider loop={false} />} />,
  <Composition key="slider-untimed" id="slider-untimed" width={320} height={240} fps={2} durationInFrames={1} component={Untimed} />,
]);
