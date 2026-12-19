import { mount } from "nsh";
import { AbsoluteFill, Composition, Svg, useCurrentFrame } from "supermotion";

const RED = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><rect x="10" y="10" width="80" height="80" fill="#ff0000" stroke="none"/></svg>';
const BLUE = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><rect x="10" y="10" width="80" height="80" fill="#0000ff" stroke="none"/></svg>';

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Svg src={() => (frame() === 0 ? RED : BLUE)} width={100} height={100} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="reactive-svg" width={120} height={120} fps={30} durationInFrames={4} component={Scene} />);
