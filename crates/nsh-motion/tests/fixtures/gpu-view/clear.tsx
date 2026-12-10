import { gpuView, mount } from "nsh";
import { AbsoluteFill, Composition } from "nsh-motion";

// The renderer the test registers as "test/clear": red from its `red` prop, green from the composition time,
// at its `alpha` (premultiplied).
const Clear = gpuView<{ red: number; alpha: number }>("test/clear", { props: ["red", "alpha"] });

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

mount(() => [
  <Composition id="clear" width={64} height={64} fps={10} durationInFrames={20} component={Full} />,
  <Composition id="translucent" width={64} height={64} fps={10} durationInFrames={20} component={Translucent} />,
  <Composition id="rounded" width={64} height={64} fps={10} durationInFrames={20} component={Rounded} />,
]);
