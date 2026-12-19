import { mount, View } from "nsh";
import { Composition, Group3D, Mesh, Scene3D, Sprite3D, interpolate, svgTexture, useCurrentFrame } from "supermotion";

type Props = {
  bad?: "neg-size" | "nan-pos" | "bad-rot" | "bad-opacity";
};

const BADGE_SVG = `<svg xmlns="http://www.w3.org/2000/svg" width="64" height="32" viewBox="0 0 64 32">
  <rect x="0" y="0" width="32" height="32" fill="#ff2020" />
  <rect x="32" y="0" width="32" height="32" fill="#20ff40" />
</svg>`;

function SpriteShowcase(props: Props) {
  const frame = useCurrentFrame();

  if (props.bad === "neg-size") {
    return (
      <View style={{ width: 160, height: 120, backgroundColor: "#000000" }}>
        <Scene3D width={160} height={120} camera={{ position: [0, 0, 5], target: [0, 0, 0], fov: 45 }} environment="none" toneMapping="linear" antialias={1}>
          <Sprite3D size={-0.5} />
        </Scene3D>
      </View>
    );
  }
  if (props.bad === "nan-pos") {
    return (
      <View style={{ width: 160, height: 120, backgroundColor: "#000000" }}>
        <Scene3D width={160} height={120} camera={{ position: [0, 0, 5], target: [0, 0, 0], fov: 45 }} environment="none" toneMapping="linear" antialias={1}>
          <Sprite3D position={[Number("nope"), 0, 0]} />
        </Scene3D>
      </View>
    );
  }
  if (props.bad === "bad-rot") {
    return (
      <View style={{ width: 160, height: 120, backgroundColor: "#000000" }}>
        <Scene3D width={160} height={120} camera={{ position: [0, 0, 5], target: [0, 0, 0], fov: 45 }} environment="none" toneMapping="linear" antialias={1}>
          <Sprite3D rotation={Number("nope")} />
        </Scene3D>
      </View>
    );
  }
  if (props.bad === "bad-opacity") {
    return (
      <View style={{ width: 160, height: 120, backgroundColor: "#000000" }}>
        <Scene3D width={160} height={120} camera={{ position: [0, 0, 5], target: [0, 0, 0], fov: 45 }} environment="none" toneMapping="linear" antialias={1}>
          <Sprite3D opacity={1.5} />
        </Scene3D>
      </View>
    );
  }

  const badge = svgTexture(BADGE_SVG, 64, 32);
  const roll = () => interpolate(frame(), [0, 3], [0, 90], { extrapolateRight: "clamp" });
  const shiftX = () => interpolate(frame(), [0, 3], [-0.4, 0.4], { extrapolateRight: "clamp" });

  return (
    <View style={{ width: 160, height: 120, backgroundColor: "#05070d" }}>
      <Scene3D
        width={160}
        height={120}
        camera={{ position: [0, 0, 5], target: [0, 0, 0], fov: 45 }}
        environment="none"
        toneMapping="linear"
        antialias={4}
      >
        <Mesh geometry="box" args={[1.6, 1.6, 0.8]} position={[0, 0, 0]} material={{ color: "#1d4ed8", unlit: true }} />
        <Group3D position={[0, 0, 0]}>
          <Sprite3D
            position={[-0.4, 0, -1.2]}
            size={[0.6, 0.6]}
            color="#ff2020"
            depthTest={true}
          />
          <Sprite3D
            position={() => [shiftX(), 0, -1.2]}
            size={[1.2, 0.6]}
            center={[0.5, 0.5]}
            rotation={roll}
            map={badge}
            depthTest={false}
          />
        </Group3D>
      </Scene3D>
    </View>
  );
}

mount(() => <Composition id="sprite-billboard" width={160} height={120} fps={30} durationInFrames={4} component={SpriteShowcase} />);
