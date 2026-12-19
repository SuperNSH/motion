import { mount, View } from "nsh";
import { Composition, Mesh, Scene3D, shaderMaterial, useCurrentFrame, useVideoConfig } from "supermotion";

const HOLO_WGSL = `
fn shade_custom(input: CustomInput) -> vec4f {
  let scan = 0.5 + 0.5 * sin(input.uv.y * params.u.freq + input.time * 6.0);
  let fresnel = pow(1.0 - clamp(dot(input.normal, input.view_dir), 0.0, 1.0), 2.0);
  let glow = params.u.tint.xyz * (0.25 + 0.75 * scan + fresnel * 0.6);
  return vec4f(glow, 1.0);
}
`;

const BAD_WGSL = `
fn shade_custom(input: CustomInput) -> vec4f {
  return vec4f(1.0, 0.0, 0.0);
}
`;

type Props = { mode?: string };

function ShaderDemo(props: Props) {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const mode = props.mode ?? "anim";
  return (
    <View style={{ width: 160, height: 120, backgroundColor: "#000000" }}>
      <Scene3D
        width={160}
        height={120}
        camera={{ position: [0, 0, 3.6], target: [0, 0, 0], fov: 45 }}
        environment="none"
        background="#05070b"
        antialias={1}
      >
        <Mesh
          geometry="sphere"
          args={[0.95]}
          material={() =>
            mode === "bad"
              ? shaderMaterial(BAD_WGSL)
              : shaderMaterial(HOLO_WGSL, {
                  time: frame() / fps,
                  uniforms: {
                    freq: 18,
                    tint: "#38bdf8",
                  },
                })
          }
        />
      </Scene3D>
    </View>
  );
}

mount(() => [
  <Composition key="shader" id="shader" width={160} height={120} fps={30} durationInFrames={4} component={ShaderDemo} />,
]);
