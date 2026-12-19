import { mount, View } from "nsh";
import { Composition, Mesh, Scene3D, svgTexture, useCurrentFrame } from "supermotion";

const QUAD_SVG = `<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32" viewBox="0 0 32 32"><rect x="0" y="0" width="16" height="16" fill="#ff0000"/><rect x="16" y="0" width="16" height="16" fill="#00ff00"/><rect x="0" y="16" width="16" height="16" fill="#0000ff"/><rect x="16" y="16" width="16" height="16" fill="#ffff00"/></svg>`;

function UvTransformScene(props: { badOffset?: boolean; badRotation?: boolean }) {
  const frame = useCurrentFrame();

  const material = () => {
    if (props.badOffset) {
      return {
        unlit: true,
        map: svgTexture(QUAD_SVG, 32, 32, { offset: [Number("nope"), 0] }),
      };
    }
    if (props.badRotation) {
      return {
        unlit: true,
        map: svgTexture(QUAD_SVG, 32, 32, { rotation: 1 / 0 }),
      };
    }
    const f = frame();
    if (f === 0) {
      return {
        unlit: true,
        map: svgTexture(QUAD_SVG, 32, 32),
      };
    }
    if (f === 1) {
      return {
        unlit: true,
        map: svgTexture(QUAD_SVG, 32, 32, { offset: [0.5, 0] }),
      };
    }
    if (f === 2) {
      return {
        unlit: true,
        map: svgTexture(QUAD_SVG, 32, 32, { rotation: Math.PI / 2 }),
      };
    }
    return {
      unlit: true,
      map: svgTexture(QUAD_SVG, 32, 32, { repeat: [2, 2], offset: [0.15, 0.25], rotation: 0.6 }),
    };
  };

  return (
    <View style={{ width: 160, height: 120, backgroundColor: "#000000" }}>
      <Scene3D
        width={160}
        height={120}
        camera={{ position: [0, 0, 4], target: [0, 0, 0], orthoHeight: 2 }}
        environment="none"
        toneMapping="linear"
        antialias={1}
      >
        <Mesh geometry="plane" args={[2, 2]} material={material} />
      </Scene3D>
    </View>
  );
}

mount(() => <Composition id="uv-transform" width={160} height={120} fps={30} durationInFrames={4} component={UvTransformScene} />);
