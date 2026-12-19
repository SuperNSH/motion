import { mount } from "nsh";
import { AbsoluteFill, Code, CodeWindow, Composition } from "supermotion";

const SOURCE = Array.from({ length: 12 }, (_, index) => `const value${index} = "a line long enough to run past the window";`).join("\n");

function Scene() {
  return (
    <AbsoluteFill style={{ padding: 20 }}>
      <CodeWindow title="WWWW" style={{ width: 320, height: 200, overflow: "visible" }}>
        <Code source={SOURCE} lang="ts" />
      </CodeWindow>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="window" width={640} height={360} fps={30} durationInFrames={1} component={Scene} />);
