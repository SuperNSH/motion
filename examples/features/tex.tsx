import { mount, Text, View, type JSX } from "nsh";
import {
  AbsoluteFill,
  Composition,
  Sequence,
  Tex,
  TexMorph,
  TexWrite,
  interpolate,
  texLayout,
  useCurrentFrame,
} from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 600;

const BACKGROUND = "linear-gradient(135deg, #0b1220 0%, #111827 55%, #05070d 100%)";
const INK = "#f8fafc";
const MUTED = "#94a3b8";
const ACCENT = "#38bdf8";
const WARM = "#fbbf24";
const LIME = "#a3e635";

function Label(props: { children: string; delay: number }) {
  const frame = useCurrentFrame();
  return (
    <View
      style={{
        position: "absolute",
        left: 120,
        top: 84,
        opacity: interpolate(frame(), [props.delay, props.delay + 14], [0, 1], {
          extrapolateLeft: "clamp",
          extrapolateRight: "clamp",
        }),
      }}
    >
      <Text style={{ color: ACCENT, fontSize: 28, fontWeight: 700, letterSpacing: 3 }}>{props.children}</Text>
    </View>
  );
}

function Centred(props: { children: JSX.Element }) {
  return <AbsoluteFill style={{ alignItems: "center", justifyContent: "center" }}>{props.children}</AbsoluteFill>;
}

function EulerScene() {
  return (
    <>
      <Label delay={0}>TEX</Label>
      <Centred>
        <Tex size={200} color={INK}>{"e^{i\\pi} + 1 = 0"}</Tex>
      </Centred>
    </>
  );
}

function QuadraticScene() {
  return (
    <>
      <Label delay={0}>TEXWRITE, WRITTEN GLYPH BY GLYPH</Label>
      <Centred>
        <TexWrite
          size={170}
          color={INK}
          in={0}
          stagger={4}
          duration={24}
          texColors={{ a: ACCENT, b: WARM, c: LIME }}
        >
          {"x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}"}
        </TexWrite>
      </Centred>
    </>
  );
}

function OperatorsScene() {
  const sum = texLayout("\\sum_{k=1}^{n} k = \\frac{n(n+1)}{2}");
  return (
    <>
      <Label delay={0}>OPERATORS, LIMITS AND BINOMIALS</Label>
      <AbsoluteFill style={{ alignItems: "center", justifyContent: "center", gap: 18 }}>
        <TexWrite size={64} color={INK} in={0} stagger={2} duration={18}>{"\\sum_{k=1}^{n} k = \\frac{n(n+1)}{2}"}</TexWrite>
        <TexWrite size={64} color={INK} in={12} stagger={2} duration={18}>{"\\prod_{k=1}^{n} k = n!"}</TexWrite>
        <TexWrite size={64} color={INK} in={24} stagger={2} duration={18}>{"\\lim_{x \\to 0} \\frac{\\sin x}{x} = 1"}</TexWrite>
        <TexWrite size={64} color={INK} in={36} stagger={2} duration={18}>{"\\binom{n}{k} = \\frac{n!}{k!\\,(n-k)!}"}</TexWrite>
      </AbsoluteFill>
      <View style={{ position: "absolute", right: 120, bottom: 84 }}>
        <Text style={{ color: MUTED, fontSize: 26, fontWeight: 600 }}>{`texLayout: ${sum()?.width.toFixed(2) ?? "measuring"} em wide`}</Text>
      </View>
    </>
  );
}

function MaxwellScene() {
  return (
    <>
      <Label delay={0}>MAXWELL'S EQUATIONS</Label>
      <AbsoluteFill style={{ alignItems: "center", justifyContent: "center", gap: 24 }}>
        <TexWrite size={76} color={INK} in={0} stagger={2} duration={20}>{"\\nabla \\cdot \\mathbf{E} = \\frac{\\rho}{\\varepsilon_0}"}</TexWrite>
        <TexWrite size={76} color={INK} in={12} stagger={2} duration={20}>{"\\nabla \\cdot \\mathbf{B} = 0"}</TexWrite>
        <TexWrite size={76} color={INK} in={24} stagger={2} duration={20}>{"\\nabla \\times \\mathbf{E} = -\\frac{\\partial \\mathbf{B}}{\\partial t}"}</TexWrite>
        <TexWrite size={76} color={INK} in={36} stagger={2} duration={20}>{"\\nabla \\times \\mathbf{B} = \\mu_0 \\mathbf{J} + \\mu_0 \\varepsilon_0 \\frac{\\partial \\mathbf{E}}{\\partial t}"}</TexWrite>
      </AbsoluteFill>
    </>
  );
}

function MatrixScene() {
  return (
    <>
      <Label delay={0}>MATRICES, TINTED BY TOKEN</Label>
      <Centred>
        <TexWrite size={130} color={INK} texColors={{ 1: ACCENT, 0: WARM }} in={0} stagger={2} duration={20}>
          {"A = \\begin{pmatrix} 1 & 2 & 3 \\\\ 0 & 1 & 4 \\\\ 5 & 6 & 0 \\end{pmatrix}"}
        </TexWrite>
      </Centred>
    </>
  );
}

function MorphScene() {
  return (
    <>
      <Label delay={0}>TEXMORPH, MATCHING GLYPHS GLIDE</Label>
      <Centred>
        <TexMorph
          size={180}
          color={INK}
          steps={["a^2", "a^2 + b^2", "c^2"]}
          at={[0, 20, 40]}
          durationInFrames={20}
        />
      </Centred>
    </>
  );
}

function Reel() {
  return (
    <AbsoluteFill style={{ backgroundImage: BACKGROUND }}>
      <Sequence from={0} durationInFrames={60} name="euler">
        <EulerScene />
      </Sequence>
      <Sequence from={60} durationInFrames={120} name="quadratic">
        <QuadraticScene />
      </Sequence>
      <Sequence from={180} durationInFrames={120} name="operators">
        <OperatorsScene />
      </Sequence>
      <Sequence from={300} durationInFrames={120} name="maxwell">
        <MaxwellScene />
      </Sequence>
      <Sequence from={420} durationInFrames={90} name="matrix">
        <MatrixScene />
      </Sequence>
      <Sequence from={510} durationInFrames={90} name="morph">
        <MorphScene />
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="tex" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} component={Reel} />
));
