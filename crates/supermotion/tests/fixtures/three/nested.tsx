import { mount, View } from "nsh";
import { Composition, Mesh, Scene3D, sceneDesc, svgTexture, useCurrentFrame } from "supermotion";

function Nested(props: { spin?: boolean }) {
  const frame = useCurrentFrame();
  const logoSvg = `<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64"><rect width="64" height="64" fill="#182030"/><circle cx="32" cy="32" r="22" fill="#f59e0b"/></svg>`;
  const uiSvg = `<svg xmlns="http://www.w3.org/2000/svg" width="160" height="120" viewBox="0 0 160 120"><rect width="160" height="120" fill="#0d1320"/><image href="embed:cube" x="12" y="12" width="76" height="76"/><rect x="96" y="18" width="52" height="24" rx="4" fill="#22c55e"/><text x="12" y="108" font-family="Inter" font-size="16" fill="#ffffff">MONITOR</text></svg>`;

  const monitorMaterial = () => {
    const angle = props.spin ? frame() * 12 : 18;
    const cubeScene = sceneDesc({
      camera: { position: [0, 0.3, 2.7], target: [0, 0, 0], fov: 42 },
      background: "#0f172a",
      environment: "none",
      toneMapping: "linear",
      antialias: 1,
      objects: [
        {
          kind: "mesh",
          geometry: "box",
          args: [1.3, 1.3, 1.3],
          rotation: [12, angle, 0],
          material: {
            unlit: true,
            map: svgTexture(logoSvg, 64, 64),
          },
        },
      ],
    });
    return {
      unlit: true,
      map: svgTexture(uiSvg, 160, 120, {
        embeds: {
          cube: { scene: cubeScene, width: 76, height: 76 },
        },
      }),
    };
  };

  return (
    <View style={{ width: 240, height: 180, backgroundColor: "#000000" }}>
      <Scene3D
        width={240}
        height={180}
        camera={{ position: [0, 0, 2.5], target: [0, 0, 0], fov: 45 }}
        background="#05070d"
        environment="none"
        toneMapping="linear"
        antialias={1}
      >
        <Mesh geometry="plane" args={[2.2, 1.65]} material={monitorMaterial} />
      </Scene3D>
    </View>
  );
}

mount(() => [
  <Composition key="nested" id="nested" width={240} height={180} fps={30} durationInFrames={1} component={Nested} />,
  <Composition
    key="nested-spin"
    id="nested-spin"
    width={240}
    height={180}
    fps={30}
    durationInFrames={4}
    component={() => <Nested spin={true} />}
  />,
]);
