import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  return <AbsoluteFill><Text>{`frame ${frame()}`}</Text></AbsoluteFill>;
}

mount(() => <Composition id="sub" width={640} height={360} fps={30} durationInFrames={10} component={Scene} />);
