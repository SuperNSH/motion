import { mount } from "nsh";
import { Composition } from "supermotion";

function Scene() {
  return null;
}

mount(() => (
  <Composition id="loudness-invalid" width={320} height={180} fps={30} durationInFrames={30} audio={{ loudness: 3 }} component={Scene} />
));
