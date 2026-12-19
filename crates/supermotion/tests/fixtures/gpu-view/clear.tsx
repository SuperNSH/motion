import { gpuView, mount, ShaderTransition, signal } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "supermotion";

// The renderers the test registers. "test/clear" animates (its green follows the frame time) and emits "drawn" with
// its red; "test/still" draws once; "test/panic" panics. Red comes from `red`, at `alpha` (premultiplied).
const Clear = gpuView<{ red: number; alpha: number }, { drawn: number }>("test/clear", {
  props: ["red", "alpha"],
  events: ["drawn"],
});
const Still = gpuView<{ red: number; alpha: number }>("test/still", { props: ["red", "alpha"] });
const Panic = gpuView("test/panic", { props: [] });

const CROSSFADE = `fn shade(uv: vec2f) -> vec4f { return mix(sample_from(uv), sample_to(uv), nsh.progress); }`;

// Read and set by the "handler" composition: its drawn event sets it to a quarter.
const red = signal(1);

function Solid(props: { red: number; alpha: number; background: string; radius: number }) {
  return (
    <AbsoluteFill style={{ backgroundColor: props.background }}>
      <Clear
        red={props.red}
        alpha={props.alpha}
        style={{ position: "absolute", left: 0, top: 0, width: 64, height: 64, borderRadius: props.radius }}
      />
    </AbsoluteFill>
  );
}

function Full() {
  return <Solid red={1} alpha={1} background="#000000" radius={0} />;
}

function Translucent() {
  return <Solid red={1} alpha={0.5} background="#ffffff" radius={0} />;
}

function Rounded() {
  return <Solid red={1} alpha={1} background="#ffffff" radius={24} />;
}

function StillView() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Still red={1} alpha={1} style={{ position: "absolute", left: 0, top: 0, width: 64, height: 64 }} />
    </AbsoluteFill>
  );
}

function Wide() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Clear red={1} alpha={1} style={{ position: "absolute", left: 0, top: 0, width: 70, height: 40 }} />
    </AbsoluteFill>
  );
}

function Handler() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Clear
        red={red()}
        alpha={1}
        onDrawn={() => red.set(0.25)}
        style={{ position: "absolute", left: 0, top: 0, width: 64, height: 64 }}
      />
    </AbsoluteFill>
  );
}

function PanicView() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Panic style={{ position: "absolute", left: 0, top: 0, width: 64, height: 64 }} />
    </AbsoluteFill>
  );
}

function Moving() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <ShaderTransition
        value={frame() >= 10 ? 1 : 0}
        source={CROSSFADE}
        duration={400}
        style={{ position: "absolute", left: 0, top: 0, width: 64, height: 64 }}
      >
        <Clear
          red={frame() >= 10 ? 0 : 1}
          alpha={1}
          style={{ position: "absolute", left: 0, top: 0, width: 64, height: 64 }}
        />
      </ShaderTransition>
    </AbsoluteFill>
  );
}

function Tiny() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#ffffff" }}>
      <Clear red={1} alpha={1} style={{ position: "absolute", left: 0, top: 0, width: 10000, height: 1 }} />
    </AbsoluteFill>
  );
}

mount(() => [
  <Composition id="clear" width={64} height={64} fps={10} durationInFrames={20} component={Full} />,
  <Composition id="translucent" width={64} height={64} fps={10} durationInFrames={20} component={Translucent} />,
  <Composition id="rounded" width={64} height={64} fps={10} durationInFrames={20} component={Rounded} />,
  <Composition id="still" width={64} height={64} fps={10} durationInFrames={20} component={StillView} />,
  <Composition id="wide" width={70} height={40} fps={10} durationInFrames={20} component={Wide} />,
  <Composition id="handler" width={64} height={64} fps={10} durationInFrames={20} component={Handler} />,
  <Composition id="panic" width={64} height={64} fps={10} durationInFrames={20} component={PanicView} />,
  <Composition id="transition" width={64} height={64} fps={10} durationInFrames={20} component={Moving} />,
  <Composition id="tiny" width={64} height={64} fps={10} durationInFrames={20} component={Tiny} />,
]);
