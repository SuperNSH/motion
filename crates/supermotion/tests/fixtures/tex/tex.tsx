import { mount } from "nsh";
import { AbsoluteFill, Composition, Tex, TexMorph, TexWrite } from "supermotion";

function Static() {
  return (
    <AbsoluteFill style={{ alignItems: "center", justifyContent: "center" }}>
      <Tex size={150}>{"\\frac{a}{b}"}</Tex>
    </AbsoluteFill>
  );
}

function Written() {
  return (
    <AbsoluteFill style={{ alignItems: "center", justifyContent: "center" }}>
      <TexWrite size={120} in={30}>{"x^2 + y^2 = z^2"}</TexWrite>
    </AbsoluteFill>
  );
}

function Morphing() {
  return (
    <AbsoluteFill style={{ alignItems: "center", justifyContent: "center" }}>
      <TexMorph size={150} texColors={{ a: "#ff0000" }} steps={["a^2", "a^2+b^2"]} at={[0, 30]} durationInFrames={20} />
    </AbsoluteFill>
  );
}

function Coloured() {
  return (
    <AbsoluteFill style={{ alignItems: "center", justifyContent: "center" }}>
      <Tex size={150} texColors={{ x: "#ff0000" }}>{"x + y"}</Tex>
    </AbsoluteFill>
  );
}

function Unknown() {
  return (
    <AbsoluteFill style={{ alignItems: "center", justifyContent: "center" }}>
      <Tex size={150}>{"a + \\foo"}</Tex>
    </AbsoluteFill>
  );
}

function Empty() {
  return (
    <AbsoluteFill style={{ alignItems: "center", justifyContent: "center" }}>
      <Tex size={150}>{"   "}</Tex>
    </AbsoluteFill>
  );
}

function Narrow() {
  return (
    <AbsoluteFill style={{ alignItems: "center", justifyContent: "center" }}>
      <Tex size={100} width={120} align="left">{"abcdef"}</Tex>
    </AbsoluteFill>
  );
}

mount(() => [
  <Composition id="static" width={640} height={360} fps={30} durationInFrames={60} component={Static} />,
  <Composition id="written" width={640} height={360} fps={30} durationInFrames={150} component={Written} />,
  <Composition id="morphing" width={640} height={360} fps={30} durationInFrames={90} component={Morphing} />,
  <Composition id="coloured" width={640} height={360} fps={30} durationInFrames={30} component={Coloured} />,
  <Composition id="empty" width={640} height={360} fps={30} durationInFrames={30} component={Empty} />,
  <Composition id="narrow" width={640} height={360} fps={30} durationInFrames={30} component={Narrow} />,
  <Composition id="unknown" width={640} height={360} fps={30} durationInFrames={30} component={Unknown} />,
]);
