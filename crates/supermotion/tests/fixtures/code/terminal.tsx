import { mount } from "nsh";
import { AbsoluteFill, Composition, Terminal } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill>
      <Terminal lines={[{ command: "npm test", output: ["PASS  listing"] }]} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="terminal" width={640} height={300} fps={30} durationInFrames={120} component={Scene} />);
