import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, loadFont } from "supermotion";

function Scene(props: { family?: string; load?: boolean }) {
  const family = props.family ?? "Custom";
  if (props.load ?? false) loadFont(family);
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Text style={{ position: "absolute", left: 16, top: 16, fontFamily: family, fontWeight: 400, fontSize: 64, color: "#ffffff" }}>
        Hello, motion
      </Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="text" width={480} height={120} fps={30} durationInFrames={2} component={Scene} />);
