import { mount } from "nsh";
import { Composition, GlossyJelly } from "supermotion";

const SIZE = { width: 240, height: 240, fps: 30, durationInFrames: 8 };

mount(() => (
  <Composition
    id="jelly"
    {...SIZE}
    background="#060a12"
    component={() => (
      <GlossyJelly
        kind="circle"
        width={240}
        height={240}
        colorMode="gradient"
        colors={["#bff3ff", "#38bdf8", "#4338ca"]}
      />
    )}
  />
));