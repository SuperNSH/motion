import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, useVideoConfig } from "supermotion";

// Shows the frame rate the component sees: the composition's own, or a --fps override.
function Scene() {
  const { fps } = useVideoConfig();
  return (
    <AbsoluteFill style={{ backgroundColor: "#101820" }}>
      <Text style={{ color: "#ffffff" }}>{`fps ${fps}`}</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="main" width={320} height={180} fps={30} durationInFrames={30} component={Scene} />);
