import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "supermotion";

const DRAW = Math.random();

function Scene() {
  const frame = useCurrentFrame();
  return <AbsoluteFill><Text>{`r ${DRAW} f ${frame()}`}</Text></AbsoluteFill>;
}

mount(() => <Composition id="prelude" width={320} height={180} fps={30} durationInFrames={5} component={Scene} />);
