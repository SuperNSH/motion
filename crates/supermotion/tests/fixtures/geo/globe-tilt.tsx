import { mount } from "nsh";
import { Composition, Globe } from "supermotion";

function Scene() {
  return <Globe size={560} tilt={95} />;
}

mount(() => <Composition id="globe-tilt" width={672} height={672} fps={30} durationInFrames={60} component={Scene} />);
