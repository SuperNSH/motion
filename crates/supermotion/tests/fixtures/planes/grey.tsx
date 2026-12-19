import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, interpolate, useCurrentFrame } from "supermotion";

const STEPS = 16;

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      {Array.from({ length: STEPS }, (_, index) => {
        const grey = Math.round((index * 255) / (STEPS - 1));
        return (
          <View
            key={index}
            style={{
              position: "absolute",
              left: index * 20,
              top: 0,
              width: 20,
              height: 180,
              backgroundColor: `rgb(${grey}, ${grey}, ${grey})`,
            }}
          />
        );
      })}
      <View
        style={{
          position: "absolute",
          left: interpolate(frame(), [0, 11], [20, 240]),
          top: 60,
          width: 60,
          height: 60,
          backgroundColor: "#202020",
        }}
      />
      <Text style={{ position: "absolute", left: 14, top: 14, fontSize: 18, color: "#ffffff" }}>{`frame ${frame()}`}</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="grey" width={320} height={180} fps={30} durationInFrames={12} component={Scene} />);
