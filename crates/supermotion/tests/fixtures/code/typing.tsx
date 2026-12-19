import { mount } from "nsh";
import { AbsoluteFill, CodeTyping, Composition } from "supermotion";

const SOURCE = "const greeting = \"hello, world\";\nconsole.log(greeting);";

function Scene() {
  return (
    <AbsoluteFill>
      <CodeTyping source={SOURCE} lang="ts" cps={10} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="typing" width={640} height={300} fps={30} durationInFrames={120} component={Scene} />);
