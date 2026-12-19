import { mount, Text, WebView } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1220" }}>
      <Text style={{ color: "#f8fafc", fontSize: 24 }}>Page preview</Text>
      <WebView html="<p>hello</p>" style={{ width: 200, height: 100 }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="main" width={320} height={180} fps={30} durationInFrames={10} component={Scene} />);
