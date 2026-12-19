import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Narration, NarrationScene, narrationDuration, sceneSequence } from "supermotion";

import timings from "./narration.json";

function Box(props: { color: string; left: number }) {
  return <View style={{ position: "absolute", left: props.left, top: 100, width: 200, height: 200, backgroundColor: props.color }} />;
}

function Scene(props: { src: string }) {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Narration timings={timings} src={props.src}>
        <NarrationScene id="a">
          <Box color="#ff0000" left={100} />
        </NarrationScene>
        <NarrationScene id="b">
          <Box color="#00ff00" left={400} />
        </NarrationScene>
      </Narration>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="narration" width={640} height={360} fps={30} durationInFrames={90} defaultProps={{ src: "tone.wav" }} component={Scene} />
));

mount(() => (
  <Composition
    id="narration-length"
    width={640}
    height={360}
    fps={30}
    durationInFrames={1}
    component={Scene}
    calculateMetadata={() => ({ durationInFrames: narrationDuration(timings, 30) })}
  />
));

mount(() => (
  <Composition
    id="narration-series"
    width={640}
    height={360}
    fps={30}
    durationInFrames={1}
    component={Scene}
    calculateMetadata={() => ({
      durationInFrames: sceneSequence(timings, 30, { pad: 10 }).reduce((sum, slot) => sum + slot.offset + slot.durationInFrames, 0),
    })}
  />
));
