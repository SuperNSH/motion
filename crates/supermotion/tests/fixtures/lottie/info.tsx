import { mount, View } from "nsh";
import { Composition, getLottieInfo } from "supermotion";
import bounce from "./bounce.json";

function Scene() {
  const info = getLottieInfo(bounce);
  return (
    <View style={{ position: "absolute", left: 0, top: 0, width: 640, height: 360, backgroundColor: "#000000" }}>
      <View style={{ position: "absolute", left: 0, top: 0, width: info.frames, height: 10, backgroundColor: "#ffffff" }} />
      <View style={{ position: "absolute", left: 0, top: 20, width: info.markers.length * 10, height: 10, backgroundColor: "#ffffff" }} />
    </View>
  );
}

mount(() => <Composition id="info" width={640} height={360} fps={30} durationInFrames={2} component={Scene} />);
