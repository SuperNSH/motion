import { mount, Text, View } from "nsh";
import { AbsoluteFill, useCurrentFrame } from "../../../../tsx/index.tsx";
import { Player } from "../../../../tsx/player.tsx";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000", alignItems: "center", justifyContent: "center" }}>
      <Text style={{ color: "#ffffff", fontSize: 40 }}>{`f ${frame()}`}</Text>
    </AbsoluteFill>
  );
}

mount(() => (
  <View style={{ flex: 1, padding: 16 }}>
    <Player width={320} height={180} fps={30} durationInFrames={10} component={Scene} />
  </View>
));
