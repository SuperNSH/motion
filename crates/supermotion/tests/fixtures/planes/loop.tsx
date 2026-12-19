import { mount, View } from "nsh";
import { AbsoluteFill, Composition, interpolate, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#102030" }}>
      <View
        style={{
          position: "absolute",
          left: interpolate(frame() % 10, [0, 9], [8, 200]),
          top: 40,
          width: 40,
          height: 40,
          backgroundColor: "#ff8800",
        }}
      />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="loop" width={240} height={120} fps={30} durationInFrames={30} component={Scene} />);
