import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Img } from "supermotion";
import orb from "./orb.png";

function Scene() {
  return (
    <AbsoluteFill>
      <View style={{ position: "absolute", left: 40, top: 100 }}>
        <Img src={orb} style={{ width: 120, height: 120 }} />
      </View>
      <View style={{ position: "absolute", left: 190, top: 100 }}>
        <Img src={orb} style={{ width: 120, height: 120 }} />
      </View>
      <View style={{ position: "absolute", left: 340, top: 100 }}>
        <Img src={orb} style={{ width: 120, height: 120 }} />
      </View>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="photos" width={640} height={360} fps={30} durationInFrames={1} background="#000000" component={Scene} />);
