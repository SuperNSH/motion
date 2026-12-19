import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, Sequence, useCurrentFrame } from "../../../../tsx/index.tsx";

import "../../../../tsx/preview.ts";
import { previewState } from "../../../../tsx/preview.ts";
import { setPreviewView } from "../../../../tsx/host";
import { NativeStudio } from "../../../../tsx/native-studio";
import { StudioButton } from "../../../../tsx/native-studio-ui";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1220", alignItems: "center", justifyContent: "center" }}>
      <Text style={{ color: "#f8fafc", fontSize: 40 }}>{`scene one ${frame()}`}</Text>
      <Sequence from={20} durationInFrames={20} name="scene-two">
        <AbsoluteFill style={{ backgroundColor: "#1e1b4b", alignItems: "center", justifyContent: "center" }}>
          <Text style={{ color: "#f8fafc", fontSize: 40 }}>scene two</Text>
        </AbsoluteFill>
      </Sequence>
    </AbsoluteFill>
  );
}

const SIDECAR = ".supermotion/studio-save.studio.json";

function setPaths(sidecar: string | undefined): void {
  (globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = sidecar === undefined ? {} : { sidecar };
}

function Harness() {
  return (
    <View style={{ flex: 1 }}>
      <NativeStudio state={previewState} />
      <View style={{ flexDirection: "row", padding: 6, gap: 6 }}>
        <StudioButton label="Point the sidecar at a file" onPress={() => void import("fs/promises").then((fs) => fs.mkdir(".supermotion", { recursive: true })).then(() => setPaths(SIDECAR)).catch(() => setPaths(SIDECAR))}>
          sidecar
        </StudioButton>
        <StudioButton label="Remove the sidecar" onPress={() => void import("fs/promises").then((fs) => fs.unlink(SIDECAR)).then(() => setPaths(undefined)).catch(() => setPaths(undefined))}>
          remove
        </StudioButton>
      </View>
    </View>
  );
}

setPreviewView(() => <Harness />);

mount(() => <Composition id="main" width={320} height={180} fps={30} durationInFrames={60} component={Scene} />);
