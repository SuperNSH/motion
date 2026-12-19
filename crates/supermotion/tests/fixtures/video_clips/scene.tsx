import { mount } from "nsh";
import { AbsoluteFill, AnimatedImage, Composition, Video } from "supermotion";
import clip from "./__CLIP__";
__EXTRA__

function Scene() {
  return <AbsoluteFill>__SCENE__</AbsoluteFill>;
}

mount(() => <Composition id="video" width={64} height={48} fps={__FPS__} durationInFrames={__FRAMES__} component={Scene} />);
