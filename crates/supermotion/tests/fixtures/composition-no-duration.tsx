import { mount } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

function Scene() {
  return <AbsoluteFill />;
}

mount(() => <Composition id="main" width={320} height={180} fps={30} component={Scene} />);
