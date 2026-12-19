import { mount } from "nsh";
import { Composition, delayRender } from "supermotion";

delayRender("held");

function Scene() {
  throw new Error("gate boom");
}

mount(() => <Composition id="error-gate" width={320} height={180} fps={30} durationInFrames={5} component={Scene} />);
