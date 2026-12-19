import { mount } from "nsh";
import { Composition } from "supermotion";

function Scene() {
  return null;
}

mount(() => (
  <Composition id="loudness" width={320} height={180} fps={30} durationInFrames={30} audio={{ loudness: -14 }} component={Scene} />
));
