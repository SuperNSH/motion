import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Effects, Fx, useCurrentFrame } from "supermotion";

type Props = {
  mode?: "wgsl" | "css" | "animated" | "dynamic-undef" | "multipass-seam" | "bad-split" | "bad-side";
  split?: number;
  splitSide?: "right" | "left";
};

function Scene(props: Props) {
  const frame = useCurrentFrame();
  const mode = props.mode ?? "wgsl";
  const chain =
    mode === "css"
      ? [Fx.invert(1)]
      : mode === "multipass-seam"
        ? [Fx.invert(1), Fx.blur(12)]
        : [Fx.tint({ color: "#00ff00", amount: 1 })];
  const split =
    mode === "animated"
      ? () => frame() / 10
      : mode === "dynamic-undef"
        ? () => (frame() === 0 ? 0.5 : undefined)
        : mode === "bad-split"
          ? 1.5
          : (props.split ?? 0.5);
  const splitSide = mode === "bad-side" ? ("top" as unknown as "right") : props.splitSide;
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Effects chain={chain} split={split} splitSide={splitSide}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 200, height: 100, backgroundColor: "#ff0000" }} />
      </Effects>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="split" width={200} height={100} fps={30} durationInFrames={11} component={Scene} />);
