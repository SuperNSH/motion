import { mount, Text } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

function First() {
  return <AbsoluteFill><Text>first</Text></AbsoluteFill>;
}

function Second() {
  return <AbsoluteFill><Text>second</Text></AbsoluteFill>;
}

mount(() => [
  <Composition id="first" width={640} height={360} fps={30} durationInFrames={10} component={First} />,
  <Composition id="second" width={640} height={360} fps={30} durationInFrames={10} component={Second} />,
]);