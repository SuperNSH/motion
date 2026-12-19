import { mount, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { AbsoluteFill, Composition, useCurrentFrame } from "../../../../tsx/index.tsx";

import "../../../../tsx/preview.ts";
import { previewState } from "../../../../tsx/preview.ts";
import { setPreviewView } from "../../../../tsx/host";
import { NativeStudio } from "../../../../tsx/native-studio";
import { createStudioStore } from "../../../../tsx/native-studio-store";

const SIDE = "/tmp/nsp-pending/scene.studio.json";
const ORIGINAL = JSON.stringify({
  format: 1,
  compositions: {
    main: {
      layers: [{ id: "original", kind: "text", name: "Original", visible: true, locked: false, from: 0, duration: 60, x: 10, y: 10, width: 120, height: 60, rotation: 0, opacity: 1, scale: 1, shadow: null, keyframes: {}, transitionIn: null, transitionOut: null, text: "Keep me", fontFamily: "Inter", fontSize: 36, fontWeight: 700, letterSpacing: 0, lineHeight: 1.2, align: "left", color: "#ffd166" }],
      markers: [{ frame: 5, label: "Keep me" }],
    },
  },
});
const writes = signal<string[]>([]);
let settleRead: (() => void) | null = null;

(globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = { entry: "/tmp/nsp-pending/scene.tsx", sidecar: SIDE };

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1220", alignItems: "center", justifyContent: "center" }}>
      <Text style={{ color: "#f8fafc", fontSize: 40 }}>{`scene ${frame()}`}</Text>
    </AbsoluteFill>
  );
}

function Harness() {
  const store = createStudioStore(previewState, {
    read: () => new Promise<string>((resolve) => { settleRead = () => resolve(ORIGINAL); }),
    write: async (_path, body) => {
      writes.set([...writes(), body]);
    },
  });
  const written = (): { id: string }[] => {
    const last = writes()[writes().length - 1];
    return last === undefined ? [] : ((JSON.parse(last).compositions as Record<string, { layers: { id: string }[] }>).main?.layers ?? []);
  };
  const readout = (id: string, value: () => string) => (
    <Text testID={id} style={{ fontSize: 10, numberOfLines: 1 }}>
      {value()}
    </Text>
  );
  return (
    <View style={{ flex: 1 }}>
      <NativeStudio state={previewState} store={store} />
      <View style={{ flexDirection: "row", padding: 6, gap: 6 }}>
        <Button accessibilityLabel="Settle the sidecar read" onPress={() => settleRead?.()} style={{ height: 28, paddingHorizontal: 10 }}>
          <Text style={{ fontSize: 12 }}>settle</Text>
        </Button>
        {readout("pending-load", () => store.loadStatus())}
        {readout("pending-writes", () => String(writes().length))}
        {readout("pending-layers", () => store.layers().map((layer) => layer.id).join(","))}
        {readout("pending-markers", () => store.markers().map((marker) => marker.label).join(","))}
        {readout("pending-written", () => written().map((layer) => layer.id).join(","))}
      </View>
    </View>
  );
}

setPreviewView(() => <Harness />);

mount(() => <Composition id="main" width={320} height={180} fps={30} durationInFrames={60} component={Scene} />);
