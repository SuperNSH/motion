import { mount, Text, View, type JSX } from "nsh";
import { AbsoluteFill, Composition, Lottie, useLottieInfo } from "supermotion";
import bounce from "../../crates/supermotion/tests/fixtures/lottie/bounce.json";
import burst from "../../crates/supermotion/tests/fixtures/lottie/burst.json";
import precomp from "../../crates/supermotion/tests/fixtures/lottie/precomp.json";
import trim from "../../crates/supermotion/tests/fixtures/lottie/trim.json";

const INK = "#f8fafc";
const MUTED = "#94a3b8";
const PANEL = "#111827";

type PanelSpec = { x: number; y: number; title: string; note: string };

const PANELS: Record<string, PanelSpec> = {
  bounce: { x: 80, y: 230, title: "Parenting and loop", note: "shape layers, a null parent, loop, markers" },
  trim: { x: 1000, y: 230, title: "Trim paths and segment", note: "trim start and end, segment 0 to 90 frames" },
  burst: { x: 80, y: 650, title: "Gradients and repeater", note: "radial gradient, 12 copies, scale and fade" },
  precomp: { x: 1000, y: 650, title: "Precomp, mask and matte", note: "time remap, mask, alpha track matte" },
};

const PANEL_WIDTH = 840;
const PANEL_HEIGHT = 380;

function Panel(props: { panel: PanelSpec; children: JSX.Element }) {
  return (
    <View style={{ position: "absolute", left: props.panel.x, top: props.panel.y, width: PANEL_WIDTH, height: PANEL_HEIGHT, backgroundColor: PANEL, borderRadius: 24, overflow: "hidden" }}>
      {props.children}
      <Text style={{ position: "absolute", left: 28, top: PANEL_HEIGHT - 84, color: INK, fontSize: 30, fontWeight: 700 }}>{props.panel.title}</Text>
      <Text style={{ position: "absolute", left: 28, top: PANEL_HEIGHT - 46, color: MUTED, fontSize: 22, fontWeight: 500 }}>{props.panel.note}</Text>
    </View>
  );
}

function Scene() {
  const badge = useLottieInfo("assets/lottie/badge.json");
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1120" }}>
      <Text style={{ position: "absolute", left: 80, top: 56, color: INK, fontSize: 56, fontWeight: 700 }}>Lottie in Super Motion</Text>
      <Text style={{ position: "absolute", left: 80, top: 124, color: MUTED, fontSize: 26, fontWeight: 500 }}>Playing Lottie JSON on the composition clock, frame by frame</Text>
      <Panel panel={PANELS.bounce}>
        <Lottie data={bounce} loop resizeMode="contain" style={{ position: "absolute", left: 0, top: 0, width: PANEL_WIDTH, height: PANEL_HEIGHT - 100 }} />
      </Panel>
      <Panel panel={PANELS.trim}>
        <Lottie data={trim} loop segment={[0, 90]} resizeMode="contain" style={{ position: "absolute", left: 0, top: 0, width: PANEL_WIDTH, height: PANEL_HEIGHT - 100 }} />
      </Panel>
      <Panel panel={PANELS.burst}>
        <Lottie data={burst} resizeMode="contain" style={{ position: "absolute", left: 0, top: 0, width: PANEL_WIDTH, height: PANEL_HEIGHT - 100 }} />
      </Panel>
      <Panel panel={PANELS.precomp}>
        <Lottie data={precomp} playbackRate={0.5} loop resizeMode="contain" style={{ position: "absolute", left: 0, top: 0, width: PANEL_WIDTH, height: PANEL_HEIGHT - 100 }} />
      </Panel>
      <View style={{ position: "absolute", left: 1700, top: 40, width: 140, height: 140 }}>
        <Lottie src="assets/lottie/badge.json" style={{ position: "absolute", left: 0, top: 0, width: 140, height: 140 }} />
        <Text style={{ position: "absolute", left: 0, top: 150, width: 140, color: MUTED, fontSize: 22, fontWeight: 500 }}>{`src · ${badge()?.duration.toFixed(1) ?? "0.0"} s`}</Text>
      </View>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="lottie" width={1920} height={1080} fps={30} durationInFrames={450} component={Scene} />);
