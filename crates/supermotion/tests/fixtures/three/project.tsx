import { mount, View } from "nsh";
import { Composition, projectToScreen } from "supermotion";

const marker = projectToScreen([0.5, 0, 0], { camera: { position: [0, 0, 4], target: [0, 0, 0], fov: 40 }, width: 320, height: 240 });

function Overlay() {
  return (
    <View style={{ width: 320, height: 240, backgroundColor: "#000000" }}>
      <View style={{ position: "absolute", left: marker.x - 4, top: marker.y - 4, width: 8, height: 8, backgroundColor: "#00ff00" }} />
    </View>
  );
}

mount(() => <Composition id="project" width={320} height={240} fps={30} durationInFrames={1} component={Overlay} />);
