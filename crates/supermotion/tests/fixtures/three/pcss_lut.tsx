import { mount, View } from "nsh";
import { Composition, Light, Mesh, Scene3D, interpolate, useCurrentFrame } from "supermotion";
import warmCube from "./warm.cube?url";

type Props = {
  mode?: "none" | "zero" | "half" | "full" | "bad-lut" | "bad-intensity" | "bad-radius" | "escape" | "pcss-none" | "pcss-zero" | "pcss-near" | "pcss-far";
  lutSrc?: string;
};

function PcssLut(props: Props) {
  const mode = props.mode ?? "full";
  const occY = mode === "pcss-near" ? 0.14 : 1.75;
  const shadowRadius =
    mode === "pcss-none"
      ? undefined
      : mode === "pcss-zero"
        ? 0
        : mode === "bad-radius"
          ? -0.2
          : 0.14;
  const post = (() => {
    switch (mode) {
      case "zero":
        return { lut: props.lutSrc ?? warmCube, lutIntensity: 0 };
      case "half":
        return { lut: props.lutSrc ?? warmCube, lutIntensity: 0.5 };
      case "full":
        return { lut: props.lutSrc ?? warmCube };
      case "bad-lut":
        return { lut: "data:text/plain,not-a-cube" };
      case "bad-intensity":
        return { lut: warmCube, lutIntensity: 1.5 };
      case "escape":
        return { lut: "../secret.cube" };
      default:
        return undefined;
    }
  })();

  return (
    <View style={{ width: 192, height: 144, backgroundColor: "#000000" }}>
      <Scene3D
        width={192}
        height={144}
        camera={{ position: [0, 5.2, 4.2], target: [0, 0, 0], fov: 45, near: 0.1, far: 100 }}
        environment="none"
        background="#1a2230"
        shadows
        antialias={1}
        toneMapping="linear"
        post={post}
      >
        <Light
          type="directional"
          intensity={1.5}
          position={[0.5, 6, 0.4]}
          shadowMapSize={512}
          shadowBounds={4.5}
          shadowRadius={shadowRadius}
        />
        <Light type="ambient" intensity={0.18} />
        <Mesh geometry="plane" args={[12, 12]} rotation={[-90, 0, 0]} material={{ color: "#cccccc", roughness: 0.9 }} />
        <Mesh geometry="box" args={[1.4, 0.16, 1.4]} position={[0, occY, 0]} material={{ color: "#4477cc", roughness: 0.6 }} />
      </Scene3D>
    </View>
  );
}

function PcssLutAnim() {
  const frame = useCurrentFrame();
  const lutIntensity = () => interpolate(frame(), [0, 3], [0, 1], { extrapolateRight: "clamp" });

  return (
    <View style={{ width: 192, height: 144, backgroundColor: "#000000" }}>
      <Scene3D
        width={192}
        height={144}
        camera={{ position: [0, 5.2, 4.2], target: [0, 0, 0], fov: 45, near: 0.1, far: 100 }}
        environment="none"
        background="#1a2230"
        shadows
        antialias={1}
        toneMapping="linear"
        post={() => ({ lut: warmCube, lutIntensity: lutIntensity() })}
      >
        <Light
          type="directional"
          intensity={1.2}
          position={[1.6, 6, 0.8]}
          shadowMapSize={512}
          shadowBounds={4.5}
          shadowRadius={0.12}
        />
        <Light
          type="spot"
          angle={35}
          intensity={28}
          position={[-1.8, 5, 0.4]}
          shadowMapSize={256}
          shadowRadius={0.18}
        />
        <Light type="ambient" intensity={0.18} />
        <Mesh geometry="plane" args={[12, 12]} rotation={[-90, 0, 0]} material={{ color: "#cccccc", roughness: 0.9 }} />
        <Mesh geometry="box" args={[1.4, 0.16, 1.4]} position={[0, 1.5, 0]} material={{ color: "#4477cc", roughness: 0.6 }} />
      </Scene3D>
    </View>
  );
}

mount(() => [
  <Composition key="pcss-lut" id="pcss-lut" width={192} height={144} fps={30} durationInFrames={1} component={PcssLut} />,
  <Composition key="pcss-lut-anim" id="pcss-lut-anim" width={192} height={144} fps={30} durationInFrames={4} component={PcssLutAnim} />,
]);
