import { mount } from "nsh";
import { AbsoluteFill, Code, CodeWindow, Composition, ThemeProvider, useCurrentFrame, type StyleId } from "supermotion";

const SAMPLE = `export function render(frame: number) {
  const exposure = 1.15;
  const antialias = 4;
  return { frame, exposure, antialias };
}`;

type Props = { theme?: StyleId };

function Scene(props: Props) {
  const frame = useCurrentFrame();
  return (
    <ThemeProvider theme={props.theme ?? "risograph-cobalt"}>
      <AbsoluteFill style={{ backgroundColor: "#f1ece0", padding: 24 }}>
        <CodeWindow
          title="render.tsx"
          theme="auto"
          badge={`LN ${String(Math.min(5, frame() + 1)).padStart(2, "0")}`}
          status="DETERMINISTIC"
          style={{ width: 700, height: 320 }}
        >
          <Code
            source={SAMPLE}
            lang="tsx"
            theme="auto"
            lineNumbers
            activeLine={1 + frame()}
            fontSize={22}
          />
        </CodeWindow>
      </AbsoluteFill>
    </ThemeProvider>
  );
}

mount(() => <Composition id="auto-contrast" width={760} height={380} fps={30} durationInFrames={4} component={Scene} />);
