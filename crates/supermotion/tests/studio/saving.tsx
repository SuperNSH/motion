import { effect, mount, signal, Text, untracked, View } from "nsh";
import { Button } from "nsh/base";
import { AbsoluteFill, Composition, useCurrentFrame } from "../../../../tsx/index.tsx";

import "../../../../tsx/preview.ts";
import { previewState } from "../../../../tsx/preview.ts";
import { setPreviewView } from "../../../../tsx/host";
import { NativeStudio } from "../../../../tsx/native-studio";
import { createStudioStore } from "../../../../tsx/native-studio-store";

const SIDE = "/tmp/nsp-saving/scene.studio.json";
const ORIGINAL = JSON.stringify({
  format: 1,
  compositions: {
    main: {
      layers: [{ id: "original", kind: "text", name: "Original", visible: true, locked: false, from: 0, duration: 60, x: 10, y: 10, width: 120, height: 60, rotation: 0, opacity: 1, scale: 1, shadow: null, keyframes: {}, transitionIn: null, transitionOut: null, text: "Keep me", fontFamily: "Inter", fontSize: 36, fontWeight: 700, letterSpacing: 0, lineHeight: 1.2, align: "left", color: "#ffd166" }],
      markers: [{ frame: 5, label: "Keep me" }],
    },
  },
});
const landed = signal<string[]>([]);
const held = signal(0);
const renders = signal(0);
let release: (() => void) | null = null;

(globalThis as { __superMotionStudioPaths?: unknown }).__superMotionStudioPaths = { entry: "/tmp/nsp-saving/scene.tsx", sidecar: SIDE };

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1220", alignItems: "center", justifyContent: "center" }}>
      <Text style={{ color: "#f8fafc", fontSize: 40 }}>{`scene ${frame}`}</Text>
    </AbsoluteFill>
  );
}

function Harness() {
  const store = createStudioStore(previewState, {
    read: async () => ORIGINAL,
    write: (_path, body) =>
      new Promise<void>((resolve) => {
        held.set(held() + 1);
        release = () => {
          release = null;
          held.set(held() - 1);
          landed.set([...landed(), body]);
          resolve();
        };
      }),
  });
  effect(() => {
    if (store.mp4Status() === "rendering") renders.set(untracked(renders) + 1);
  });
  const idsOf = (body: string): string => {
    const last = landed()[landed().length - 1];
    const main = last === undefined ? undefined : (JSON.parse(last).compositions as Record<string, { layers: { id: string }[] }>).main;
    return (main?.layers ?? []).map((layer) => layer.id).join(",");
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
        <Button accessibilityLabel="Release the held write" onPress={() => release?.()} style={{ height: 28, paddingHorizontal: 10 }}>
          <Text style={{ fontSize: 12 }}>release</Text>
        </Button>
        {readout("saving-load", () => store.loadStatus())}
        {readout("saving-held", () => String(held()))}
        {readout("saving-landed", () => String(landed().length))}
        {readout("saving-written", () => idsOf())}
        {readout("saving-status", () => store.saveStatus())}
        {readout("saving-dirty", () => String(store.dirty()))}
        {readout("saving-mp4", () => store.mp4Status())}
        {readout("saving-renders", () => String(renders()))}
        {readout("saving-layers", () => store.layers().map((layer) => layer.id).join(","))}
      </View>
    </View>
  );
}

setPreviewView(() => <Harness />);

mount(() => <Composition id="main" width={320} height={180} fps={30} durationInFrames={60} component={Scene} />);
