import { mount, Text } from "nsh";
import { Button } from "nsh/base";
import { AbsoluteFill, Composition } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill>
      <Button onPress={() => {}}>
        <Text>from nsh/base</Text>
      </Button>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="base" width={320} height={180} fps={30} durationInFrames={10} component={Scene} />);