import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, Freeze, useAnimatedFrame, useCurrentFrame } from "supermotion";

function Child() {
  const frame = useCurrentFrame();
  const animated = useAnimatedFrame();
  return (
    <AbsoluteFill>
      <View style={{ position: "absolute", left: 0, top: 0, width: 10, height: 10, backgroundColor: "#ff0000", translate: [animated.mul(10), 0] }} />
      <Text style={{ fontSize: 24, color: "#ffffff" }}>{`in ${frame()}`}</Text>
    </AbsoluteFill>
  );
}

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Freeze frame={Math.min(frame(), 3)}>
        <Child />
      </Freeze>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="freeze-follow" width={320} height={180} fps={30} durationInFrames={12} component={Scene} />);
