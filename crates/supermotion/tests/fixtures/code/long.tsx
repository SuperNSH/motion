import { mount } from "nsh";
import { AbsoluteFill, Code, Composition } from "supermotion";

const SOURCE = Array.from({ length: 501 }, (_, index) => `const value${index} = ${index};`).join("\n");

function Scene() {
  return (
    <AbsoluteFill>
      <Code source={SOURCE} lang="ts" />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="long" width={640} height={360} fps={30} durationInFrames={2} component={Scene} />);
