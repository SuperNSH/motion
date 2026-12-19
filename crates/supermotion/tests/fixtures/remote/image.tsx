import { mount } from "nsh";
import { AbsoluteFill, Composition, Img } from "supermotion";

function Scene(props: { src: string }) {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Img src={props.src} style={{ position: "absolute", left: 0, top: 0, width: 320, height: 180 }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="image" width={320} height={180} fps={30} durationInFrames={2} component={Scene} />);
