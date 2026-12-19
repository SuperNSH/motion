import { mount, View } from "nsh";
import { AbsoluteFill, Composition, createRandom, fbm, interpolateStyle, noise3D, useCurrentFrame, wiggle } from "supermotion";

function Scene() {
  const frame = useCurrentFrame();
  const random = createRandom(7);
  const heights = [
    50 + 40 * noise3D(0.3, 0.5, 1.5, 4),
    50 + 40 * fbm(0.3, 0.7, { octaves: 3, seed: 2 }),
    50 + wiggle(10, { freq: 0.5, amp: 20, seed: 3 }),
    10 * random.int(1, 6),
    random.pick([20, 40, 60]),
    Math.max(1, Math.round(random.gaussian(50, 10))),
    random.shuffle([10, 20, 30, 40])[0],
  ];
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      {heights.map((height, index) => (
        <View style={{ position: "absolute", left: 20 + 30 * index, top: 200 - height, width: 20, height, backgroundColor: "#ffffff" }} />
      ))}
      <View style={{ position: "absolute", left: 0, top: 150, width: 10, height: 10, backgroundColor: "#ffffff", transform: `translateX(${interpolateStyle(frame(), [0, 10], ["0px", "100px"])})` }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="values" width={240} height={200} fps={30} durationInFrames={20} component={Scene} />);
