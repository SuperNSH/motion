import { mount, Shader } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

const SOURCE = `fn shade(uv: vec2f) -> vec4f { return vec4f(uv, fract(nsh.time), 1.0); }`;

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Shader source={SOURCE} style={{ position: "absolute", left: 0, top: 0, width: 64, height: 64 }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="clock" width={64} height={64} fps={30} durationInFrames={20} component={Scene} />);
