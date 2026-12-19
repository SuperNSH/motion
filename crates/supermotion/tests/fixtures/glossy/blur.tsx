import { mount } from "nsh";
import { Composition, BlurRevealText, useCurrentFrame } from "supermotion";

function Reveal() {
  const frame = useCurrentFrame();
  return (
    <BlurRevealText
      text="Planning your route"
      progress={() => frame() / 30}
      style={{ fontSize: 44, fontWeight: 700, color: "#f8fafc" }}
    />
  );
}

mount(() => (
  <Composition id="blur" width={640} height={200} fps={30} durationInFrames={31} background="#05080f" component={Reveal} />
));