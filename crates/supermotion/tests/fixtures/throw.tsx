import { mount } from "nsh";
import { Composition } from "supermotion";

function Scene() {
  throw new Error("boom");
}

mount(() => <Composition id="throw" width={320} height={180} fps={30} durationInFrames={10} component={Scene} />);
