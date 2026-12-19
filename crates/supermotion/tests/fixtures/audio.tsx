import { mount, Text } from "nsh";
import { AbsoluteFill, Audio, Composition, Sequence, useCurrentFrame } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill>
      <Text>{`f ${frame()}`}</Text>
      <Sequence from={10} durationInFrames={20}>
        <Audio src="clip.wav" from={5} trimStart={1} trimEnd={3} volume={0.5} />
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="audio" width={640} height={360} fps={30} durationInFrames={60} component={Scene} />);