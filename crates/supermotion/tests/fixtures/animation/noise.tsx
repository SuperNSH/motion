import { mount, View } from "nsh";
import { AbsoluteFill, Composition, createRandom, fbm, noise2D } from "supermotion";

type Props = { seed: string };

function Scene(props: Props) {
  const random = createRandom(props.seed);
  const heights = random.shuffle(Array.from({ length: 32 }, (_, index) => 20 + index * 2));
  const tints = Array.from({ length: 32 }, (_, index) => {
    const shade = noise2D(index * 0.4, 1.5, 3) + fbm(index * 0.3, 0.7, { octaves: 3 });
    return Math.min(255, Math.max(0, Math.round(128 + 100 * shade)));
  });
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000", flexDirection: "row", alignItems: "flex-end" }}>
      {heights.map((height, index) => (
        <View style={{ width: 10, height, marginLeft: 2, backgroundColor: `rgb(${tints[index]}, 255, 255)` }} />
      ))}
    </AbsoluteFill>
  );
}

mount(() => <Composition id="noise" width={400} height={100} fps={30} durationInFrames={1} defaultProps={{ seed: "a" }} component={Scene} />);
