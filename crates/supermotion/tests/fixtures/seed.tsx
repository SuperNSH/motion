import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  return <AbsoluteFill><Text>{`r ${Math.random().toFixed(12)} f ${frame()}`}</Text></AbsoluteFill>;
}

mount(() => <Composition id="seeded" width={640} height={360} fps={30} durationInFrames={10} seed={7} component={Scene} />);