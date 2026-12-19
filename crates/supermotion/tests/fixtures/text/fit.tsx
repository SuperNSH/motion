import { mount } from "nsh";
import { AbsoluteFill, Composition, FitText } from "supermotion";

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <FitText within={300} min={8} max={200} color="#ffffff" fontWeight={700}>
        A long headline that must not overflow
      </FitText>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="fit" width={400} height={200} fps={30} durationInFrames={1} component={Scene} />);
