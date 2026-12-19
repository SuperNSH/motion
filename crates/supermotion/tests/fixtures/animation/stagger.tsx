import { mount, View } from "nsh";
import { AbsoluteFill, Animate, Composition, Easing, Stagger } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Stagger each={5}>
        {[0, 1, 2].map((index) => (
          <Animate in="fade" inFrames={10} easing={Easing.linear} style={{ position: "absolute", left: 20 + 60 * index, top: 20 }}>
            <View style={{ width: 40, height: 40, backgroundColor: "#ffffff" }} />
          </Animate>
        ))}
      </Stagger>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="stagger" width={200} height={80} fps={30} durationInFrames={40} component={Scene} />);
