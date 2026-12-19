import { mount, ShaderEffect, View } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

const INVERT = `fn shade(uv: vec2f) -> vec4f { let c = sample_content(uv); return vec4f(1.0 - c.rgb, c.a); }`;

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <ShaderEffect source={INVERT} style={{ position: "absolute", left: 0, top: 0, width: 64, height: 64 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 64, height: 32, backgroundColor: "#ff0000" }} />
      </ShaderEffect>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="effect" width={64} height={64} fps={30} durationInFrames={20} component={Scene} />);
