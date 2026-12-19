import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, continueRender, delayRender, useCurrentFrame } from "supermotion";

const handle = delayRender("raf-release");
requestAnimationFrame(() => continueRender(handle));

function Scene() {
  const frame = useCurrentFrame();
  return <AbsoluteFill><Text>{`ready ${frame()}`}</Text></AbsoluteFill>;
}

mount(() => <Composition id="raf" width={320} height={180} fps={30} durationInFrames={5} component={Scene} />);
