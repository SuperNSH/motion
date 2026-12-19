import { mount, ShaderTransition, View } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "supermotion";

const CROSSFADE = `fn shade(uv: vec2f) -> vec4f { return mix(sample_from(uv), sample_to(uv), nsh.progress); }`;

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <ShaderTransition
        value={frame() >= 10 ? 1 : 0}
        source={CROSSFADE}
        duration={400}
        style={{ position: "absolute", left: 0, top: 0, width: 64, height: 64 }}
      >
        <View
          style={{
            position: "absolute",
            left: 0,
            top: 0,
            width: 64,
            height: 64,
            backgroundColor: frame() >= 10 ? "#0000ff" : "#ff0000",
          }}
        />
      </ShaderTransition>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="transition" width={64} height={64} fps={30} durationInFrames={40} component={Scene} />);
