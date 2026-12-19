import { mount, View } from "nsh";
import { enablePreview, previewCompositions, setPreviewView } from "../../../../tsx/host.ts";
import { createPlayer } from "../../../../tsx/player.tsx";
import { NativeStudio } from "../../../../tsx/native-studio.tsx";
import { AbsoluteFill, Composition, useCurrentFrame } from "../../../../tsx/index.tsx";
import { Light, Mesh, Scene3D, Text3D } from "../../../../tsx/three.tsx";

enablePreview();

function Shot() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#0a0d14" }}>
      <Scene3D
        width={320}
        height={180}
        camera={() => ({ position: [Math.sin(frame() * 0.1) * 3, 1.2, 4], target: [0, 0, 0] })}
        environment="studio"
      >
        <Light type="directional" intensity={2} position={[3, 5, 4]} />
        <Mesh geometry="box" args={[1, 1, 1]} material={{ color: "#38bdf8" }} />
        <Text3D size={0.5} depth={0.1}>HI</Text3D>
      </Scene3D>
    </AbsoluteFill>
  );
}

const state = createPlayer({ entries: () => previewCompositions() });
setPreviewView(() => <NativeStudio state={state} />);

mount(() => (
  <View style={{ flex: 1 }}>
    <Composition id="shot3d" width={320} height={180} fps={30} durationInFrames={30} component={Shot} />
  </View>
));
