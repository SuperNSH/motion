import { mount, Text } from "nsh";
import { AbsoluteFill, Still, useCurrentFrame } from "supermotion";

function Poster() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill>
      <Text>{`poster ${frame()}`}</Text>
    </AbsoluteFill>
  );
}

mount(() => <Still id="poster" width={320} height={180} component={Poster} />);
