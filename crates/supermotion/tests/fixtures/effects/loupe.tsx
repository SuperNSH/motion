import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Loupe, useCurrentFrame } from "supermotion";

const SIZE = { width: 420, height: 280, fps: 30, durationInFrames: 10 };

function TargetContent() {
  return (
    <View style={{ width: 200, height: 200, backgroundColor: "#0000ff", position: "relative" }}>
      <View style={{ position: "absolute", left: 120, top: 60, width: 20, height: 20, backgroundColor: "#00ff00" }} />
      <View style={{ position: "absolute", left: 40, top: 120, width: 20, height: 20, backgroundColor: "#ff0000" }} />
    </View>
  );
}

function StaticLoupe() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Loupe
        size={160}
        zoom={2}
        focusX={130}
        focusY={70}
        contentWidth={200}
        contentHeight={200}
        label="2.0x ZOOM"
        style={{ position: "absolute", left: 220, top: 40 }}
      >
        <TargetContent />
      </Loupe>
    </AbsoluteFill>
  );
}

function DynamicLoupe() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Loupe
        size={160}
        zoom={2}
        focusX={() => (frame() < 5 ? 130 : 50)}
        focusY={() => (frame() < 5 ? 70 : 130)}
        contentWidth={200}
        contentHeight={200}
        style={{ position: "absolute", left: 220, top: 40 }}
      >
        <TargetContent />
      </Loupe>
    </AbsoluteFill>
  );
}

function BadZoom() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Loupe size={160} zoom={1} focusX={50} focusY={50} contentWidth={200} contentHeight={200}>
        <TargetContent />
      </Loupe>
    </AbsoluteFill>
  );
}

mount(() => [
  <Composition id="static" {...SIZE} component={StaticLoupe} />,
  <Composition id="dynamic" {...SIZE} component={DynamicLoupe} />,
  <Composition id="bad-zoom" {...SIZE} component={BadZoom} />,
]);
