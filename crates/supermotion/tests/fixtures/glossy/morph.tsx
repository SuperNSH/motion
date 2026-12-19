import { mount } from "nsh";
import { Composition, GooeyMorph, useCurrentFrame } from "supermotion";

function Morph() {
  const frame = useCurrentFrame();
  return (
    <GooeyMorph
      from="pin"
      to="bag"
      progress={() => frame() / 30}
      width={240}
      height={240}
      gooiness={1}
      fromColors={["#a7f3d0", "#10b981", "#065f46"]}
      toColors={["#fde68a", "#f59e0b", "#b45309"]}
    />
  );
}

mount(() => (
  <Composition id="morph" width={240} height={240} fps={30} durationInFrames={31} background="#060a12" component={Morph} />
));