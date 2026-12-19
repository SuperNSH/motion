import { mount } from "nsh";
import { cancelRender, Composition } from "supermotion";

function Scene() {
  cancelRender("the deliberate failure reached the render");
  return <Composition id="geometry-fails" width={320} height={200} fps={30} durationInFrames={1} component={() => null} />;
}

mount(() => <Scene />);
