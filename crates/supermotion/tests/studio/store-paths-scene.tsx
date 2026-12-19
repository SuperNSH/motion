import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "../../../../tsx/index.tsx";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1220", alignItems: "center", justifyContent: "center" }}>
      <Text style={{ color: "#f8fafc", fontSize: 40 }}>{`scene ${frame()}`}</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="main" width={320} height={180} fps={30} durationInFrames={60} component={Scene} />);
