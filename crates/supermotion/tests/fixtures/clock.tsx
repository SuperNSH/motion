import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  return <AbsoluteFill><Text>{`f ${frame()} p ${performance.now().toFixed(3)}`}</Text></AbsoluteFill>;
}

mount(() => <Composition id="clock" width={640} height={360} fps={30} durationInFrames={60} component={Scene} />);
