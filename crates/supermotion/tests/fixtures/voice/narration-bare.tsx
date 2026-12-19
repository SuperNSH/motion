import { mount } from "nsh";
import { Composition, Narration } from "supermotion";

function DefaultVoice() {
  return <Narration src="tone.wav" />;
}

function ExplicitNonVoice() {
  return <Narration src="tone.wav" voice={false} />;
}

mount(() => (
  <>
    <Composition id="bare" width={320} height={180} fps={30} durationInFrames={30} component={DefaultVoice} />
    <Composition id="non-voice" width={320} height={180} fps={30} durationInFrames={30} component={ExplicitNonVoice} />
  </>
));
