import { mount, View } from "nsh";
import { Composition, useLottieInfo } from "supermotion";

function Scene() {
  const info = useLottieInfo("bounce.json");
  return (
    <If when={info() !== null}>
      {() => {
        const value = info();
        if (value === null) return null;
        return (
          <View style={{ position: "absolute", left: 0, top: 0, width: 640, height: 360, backgroundColor: "#000000" }}>
            <View style={{ position: "absolute", left: 0, top: 0, width: value.frames, height: 10, backgroundColor: "#ffffff" }} />
            <View style={{ position: "absolute", left: 0, top: 20, width: value.markers.length * 10, height: 10, backgroundColor: "#ffffff" }} />
          </View>
        );
      }}
    </If>
  );
}

mount(() => <Composition id="info_src" width={640} height={360} fps={30} durationInFrames={2} component={Scene} />);
