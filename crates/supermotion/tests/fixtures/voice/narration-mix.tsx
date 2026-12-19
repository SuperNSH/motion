import { mount } from "nsh";
import { Composition, Narration } from "supermotion";

import timings from "./narration.json";

function Scene() {
  return (
    <Narration
      timings={timings}
      src="tone.wav"
      voice
      duckUnderVoice={{ depthDb: -6 }}
      preservePitch={false}
      audioStreamIndex={1}
      loopVolumeCurveBehavior="repeat"
    />
  );
}

mount(() => <Composition id="narration-mix" width={320} height={180} fps={30} durationInFrames={30} component={Scene} />);
