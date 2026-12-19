import { mount, Text, View } from "nsh";
import {
  AbsoluteFill,
  Code,
  CodeMorph,
  CodeTyping,
  CodeWindow,
  Composition,
  Sequence,
  Terminal,
  interpolate,
  useCurrentFrame,
  type CodeTheme,
} from "supermotion";

const STAGE = "#0b1020";
const MUTED = "#94a3b8";

const SCAN = `import { useCurrentFrame } from "supermotion";

export function Card(props: { title: string }) {
  const frame = useCurrentFrame();
  return <Text>{props.title} {frame()}</Text>;
}
export const lines = 8;`;

const MORPH_STEPS = [
  `const total = items.map((item) => item.price);
const tax = total * 0.2;`,
  `const subtotal = items.reduce((sum, item) => sum + item.price, 0);
const tax = subtotal * 0.2;`,
  `const subtotal = sum(prices);
const total = subtotal + subtotal * 0.2;`,
];

const TYPED = `type Frame = { index: number };

export function frameLabel(frame: Frame): string {
  return \`frame \${frame.index}\`;
}`;

const SNIPPET = `const fps = 30;
export function seconds(frames: number): number {
  return frames / fps;
}`;

const THEMES: CodeTheme[] = ["dark", "light", "dracula", "nord", "github", "monokai"];

function Caption(props: { title: string; detail: string; delay?: number }) {
  const frame = useCurrentFrame();
  const enter = () =>
    interpolate(frame(), [props.delay ?? 0, (props.delay ?? 0) + 14], [0, 1], {
      extrapolateRight: "clamp",
      extrapolateLeft: "clamp",
    });
  return (
    <View style={{ position: "absolute", left: 120, top: 96, gap: 10 }}>
      <Text style={{ color: "#e2e8f0", fontSize: 46, fontWeight: 700, opacity: enter() }}>{props.title}</Text>
      <Text style={{ color: MUTED, fontSize: 24, opacity: enter() }}>{props.detail}</Text>
    </View>
  );
}

function Highlighted() {
  const frame = useCurrentFrame();
  const slide = () => interpolate(frame(), [0, 18], [40, 0], { extrapolateRight: "clamp" });
  return (
    <AbsoluteFill style={{ justifyContent: "center", alignItems: "center" }}>
      <View style={{ marginTop: slide() }}>
        <CodeWindow title="scan.tsx" theme="dark">
          <Code source={SCAN} lang="tsx" theme="dark" lineNumbers highlight="3-4" focus fontSize={30} />
        </CodeWindow>
      </View>
    </AbsoluteFill>
  );
}

function Morphing() {
  const frame = useCurrentFrame();
  const at = () => interpolate(frame(), [0, 84], [0, 2], { extrapolateRight: "clamp" });
  return (
    <AbsoluteFill style={{ justifyContent: "center", alignItems: "center" }}>
      <CodeWindow title="pricing.ts" theme="github">
        <CodeMorph steps={MORPH_STEPS} lang="ts" theme="github" fontSize={34} at={at()} />
      </CodeWindow>
    </AbsoluteFill>
  );
}

function Typing() {
  return (
    <AbsoluteFill style={{ justifyContent: "center", alignItems: "center", flexDirection: "row", gap: 48 }}>
      <CodeWindow title="frame.ts" theme="monokai" style={{ height: 420 }}>
        <CodeTyping source={TYPED} lang="ts" theme="monokai" cps={54} fontSize={26} />
      </CodeWindow>
      <CodeWindow title="zsh" theme="nord" style={{ height: 420 }}>
        <Terminal
          theme="nord"
          fontSize={26}
          cps={36}
          lines={[
            { command: "supermotion render hero.tsx", output: ["rendering 360 frames", "wrote hero.mp4"] },
            { command: "supermotion check hero.tsx", output: ["0 findings"] },
          ]}
        />
      </CodeWindow>
    </AbsoluteFill>
  );
}

function ThemeCell(props: { theme: CodeTheme; column: number; row: number }) {
  const x = 120 + props.column * 920;
  const y = 280 + props.row * 255;
  return (
    <View style={{ position: "absolute", left: x, top: y, gap: 8 }}>
      <Text style={{ color: MUTED, fontSize: 22, fontWeight: 600 }}>{props.theme}</Text>
      <Code source={SNIPPET} lang="ts" theme={props.theme} fontSize={24} lineNumbers />
    </View>
  );
}

function Themes() {
  return (
    <AbsoluteFill>
      <Caption title="Six themes" detail="dark, light, dracula, nord, github and monokai" />
      {THEMES.map((theme, index) => (
        <ThemeCell theme={theme} column={index % 2} row={Math.floor(index / 2)} />
      ))}
    </AbsoluteFill>
  );
}

function Reel() {
  return (
    <AbsoluteFill style={{ backgroundColor: STAGE }}>
      <Sequence from={0} durationInFrames={90}>
        <Caption title="<Code> with highlight and focus" detail="lineNumbers, a highlighted range, and focus" />
        <Highlighted />
      </Sequence>
      <Sequence from={90} durationInFrames={90}>
        <Caption title="<CodeMorph> between three steps" detail="tokens glide, removals fade, insertions rise" />
        <Morphing />
      </Sequence>
      <Sequence from={180} durationInFrames={90}>
        <Caption title="<CodeTyping> and <Terminal>" detail="typed at a set speed, output printed after each command" />
        <Typing />
      </Sequence>
      <Sequence from={270} durationInFrames={90}>
        <Themes />
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="code" width={1920} height={1080} fps={30} durationInFrames={360} component={Reel} />);
