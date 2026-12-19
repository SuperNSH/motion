import { mount } from "nsh";
import { AbsoluteFill, Code, CodeWindow, Composition, ThemeProvider } from "supermotion";

const SAMPLE = "const a = 1;\nconst b = 2;\nconst c = a + b;\n";

function Scene() {
  return (
    <ThemeProvider theme="risograph-cobalt">
      <AbsoluteFill style={{ backgroundColor: "#000000", padding: 24 }}>
        <CodeWindow
          title="app.tsx"
          theme="auto"
          badge="LN 02"
          status="JETBRAINS MONO"
          statusRight="30 FPS"
          style={{ width: 592, height: 312 }}
        >
          <Code source={SAMPLE} lang="tsx" theme="auto" lineNumbers activeLine={2} fontSize={22} />
        </CodeWindow>
      </AbsoluteFill>
    </ThemeProvider>
  );
}

mount(() => <Composition id="themed-window" width={640} height={360} fps={30} durationInFrames={2} component={Scene} />);
