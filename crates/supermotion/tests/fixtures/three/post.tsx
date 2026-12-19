import { mount, View } from "nsh";
import { Composition, Light, Mesh, Scene3D, interpolate, useCurrentFrame } from "supermotion";

type Props = {
  mode?: "none" | "null" | "defaults" | "bad-vignette" | "bad-ca" | "bad-saturation" | "bad-contrast" | "bad-grain" | "bad-seed" | "nan";
};

function PostReactive() {
  const frame = useCurrentFrame();
  const vignette = () => interpolate(frame(), [0, 3], [0.2, 0.8], { extrapolateRight: "clamp" });

  return (
    <View style={{ width: 160, height: 120, backgroundColor: "#000000" }}>
      <Scene3D
        width={160}
        height={120}
        camera={{ position: [0, 0, 5], target: [0, 0, 0], fov: 45, near: 0.1, far: 100 }}
        environment="none"
        background="#556688"
        antialias={1}
        toneMapping="linear"
        post={() => ({
          vignette: vignette(),
          chromaticAberration: 0.025,
          saturation: 1.3,
          contrast: 1.2,
          grain: 0.08,
          grainSeed: frame(),
        })}
      >
        <Light type="ambient" intensity={1} />
        <Mesh
          geometry="plane"
          args={[0.5, 3.6]}
          position={[-1.3, 0, 0]}
          material={{ color: "#ffffff", unlit: true }}
        />
        <Mesh
          geometry="box"
          args={[1.2, 1.2, 0.4]}
          position={[0.8, 0, 0]}
          material={{ color: "#ff5522", unlit: true }}
        />
      </Scene3D>
    </View>
  );
}

function PostBaseline(props: Props) {
  const postProp = (() => {
    switch (props.mode) {
      case "null":
        return null;
      case "defaults":
        return { vignette: 0, chromaticAberration: 0, saturation: 1, contrast: 1, grain: 0, grainSeed: 12 };
      case "bad-vignette":
        return { vignette: 1.2 };
      case "bad-ca":
        return { chromaticAberration: 0.08 };
      case "bad-saturation":
        return { saturation: -0.1 };
      case "bad-contrast":
        return { contrast: 3.5 };
      case "bad-grain":
        return { grain: 0.7 };
      case "bad-seed":
        return { grainSeed: -1 };
      case "nan":
        return { vignette: Number("nope") };
      default:
        return undefined;
    }
  })();

  return (
    <View style={{ width: 160, height: 120, backgroundColor: "#000000" }}>
      <Scene3D
        width={160}
        height={120}
        camera={{ position: [0, 0, 5], target: [0, 0, 0], fov: 45, near: 0.1, far: 100 }}
        environment="none"
        background="#556688"
        antialias={1}
        toneMapping="linear"
        post={postProp}
      >
        <Light type="ambient" intensity={1} />
        <Mesh
          geometry="plane"
          args={[0.5, 3.6]}
          position={[-1.3, 0, 0]}
          material={{ color: "#ffffff", unlit: true }}
        />
        <Mesh
          geometry="box"
          args={[1.2, 1.2, 0.4]}
          position={[0.8, 0, 0]}
          material={{ color: "#ff5522", unlit: true }}
        />
      </Scene3D>
    </View>
  );
}

mount(() => [
  <Composition key="post-reactive" id="post-reactive" width={160} height={120} fps={30} durationInFrames={4} component={PostReactive} />,
  <Composition key="post-baseline" id="post-baseline" width={160} height={120} fps={30} durationInFrames={1} component={PostBaseline} />,
]);
