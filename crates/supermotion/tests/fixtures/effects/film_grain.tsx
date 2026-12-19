import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Effects, Fx } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Effects chain={[Fx.filmGrain({ amount: 0.3 })]} style={{ position: "absolute", left: 0, top: 0, width: 100, height: 100 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 100, height: 100, backgroundColor: "#000000" }} />
      </Effects>
      <Effects chain={[Fx.filmGrain({ amount: 0.3 })]} style={{ position: "absolute", left: 100, top: 0, width: 100, height: 100 }}>
        <View style={{ position: "absolute", left: 0, top: 0, width: 100, height: 100, backgroundColor: "#808080" }} />
      </Effects>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="film-grain" width={200} height={100} fps={30} durationInFrames={4} component={Scene} />);
