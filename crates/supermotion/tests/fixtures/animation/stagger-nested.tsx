import { mount, View } from "nsh";
import { AbsoluteFill, Animate, Composition, Easing, Stagger } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Stagger each={10}>
        <Animate in="fade" inFrames={30} stagger={5} easing={Easing.linear} style={{ position: "absolute", left: 0, top: 20, flexDirection: "row" }}>
          {[0, 1, 2].map((index) => (
            <View style={{ width: 40, height: 40, marginLeft: 20, backgroundColor: "#ffffff" }} />
          ))}
        </Animate>
      </Stagger>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="stagger-nested" width={240} height={80} fps={30} durationInFrames={60} component={Scene} />);
