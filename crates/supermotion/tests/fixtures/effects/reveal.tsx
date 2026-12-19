import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Reveal } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Reveal kind="left" durationInFrames={30}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 200, height: 100, backgroundColor: "#ff0000" }} />
      </Reveal>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="reveal" width={200} height={100} fps={30} durationInFrames={30} component={Scene} />);
