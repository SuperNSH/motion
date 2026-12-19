import { mount, Shader, signal } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

const SOURCE = `struct Uniforms { color: vec4f }
fn shade(uv: vec2f) -> vec4f { return uniforms.color; }`;

const tint = signal("#ff0000");

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Shader
        source={SOURCE}
        uniforms={{ color: tint() }}
        onReady={() => tint.set("#0000ff")}
        style={{ position: "absolute", left: 0, top: 0, width: 64, height: 64 }}
      />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="ready" width={64} height={64} fps={30} durationInFrames={6} component={Scene} />);
