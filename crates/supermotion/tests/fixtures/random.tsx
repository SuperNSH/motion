import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, random, useCurrentFrame } from "supermotion";

let draws = 0;

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill>
      <Text>{`r ${Math.random().toFixed(12)} p ${random("x").toFixed(12)} f ${frame()} d ${(draws += 1)}`}</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="random" width={640} height={360} fps={30} durationInFrames={40} component={Scene} />);