import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, loadFontFile } from "supermotion";

function Scene(props: { src: string }) {
  const family = loadFontFile(props.src);
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Text style={{ position: "absolute", left: 16, top: 16, fontFamily: family(), fontWeight: 400, fontSize: 64, color: "#ffffff" }}>
        Hello, motion
      </Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="font-file" width={480} height={120} fps={30} durationInFrames={2} component={Scene} />);
