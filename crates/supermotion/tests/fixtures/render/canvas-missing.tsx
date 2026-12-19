import { Canvas, mount } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Canvas
        style={{ position: "absolute", left: 0, top: 0, width: 320, height: 180 }}
        draw={(cx) => {
          cx.drawImage("asset:/missing.png", 0, 0, 64, 64);
        }}
      />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="canvas-missing" width={320} height={180} fps={30} durationInFrames={1} component={Scene} />);
