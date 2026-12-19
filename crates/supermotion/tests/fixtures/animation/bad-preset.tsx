import { mount, View } from "nsh";
import { AbsoluteFill, Animate, Composition } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill>
      <Animate in={"slide-sideways" as "fade"}>
        <View style={{ width: 10, height: 10, backgroundColor: "#ffffff" }} />
      </Animate>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="bad" width={40} height={40} fps={30} durationInFrames={5} component={Scene} />);
