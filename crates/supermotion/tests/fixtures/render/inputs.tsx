import { mount, View } from "nsh";
import { Input } from "nsh/base";
import { AbsoluteFill, Composition } from "supermotion";

const box = { width: 200, height: 40, fontSize: 24, color: "#ffffff" } as const;

function Scene() {
  return (
    <AbsoluteFill>
      <View style={{ position: "absolute", top: 0 }}>
        <Input placeholder="Name" style={box} />
      </View>
      <View style={{ position: "absolute", top: 50 }}>
        <Input value="Ada" style={box} />
      </View>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="inputs" width={200} height={150} fps={30} durationInFrames={1} component={Scene} />);
