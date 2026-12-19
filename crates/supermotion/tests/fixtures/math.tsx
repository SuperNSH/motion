import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, Easing, interpolate, spring, stagger, useCurrentFrame } from "supermotion";

const curve = Easing.bezier(0.42, 0, 0.58, 1);

function Scene() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill>
      <Text>{`interp ${interpolate(frame(), [0, 30], [0, 100], { easing: Easing.in(Easing.quad), extrapolateRight: "clamp" })}`}</Text>
      <Text>{`spring ${spring({ frame: frame(), fps: 30, config: { stiffness: 100, damping: 10 } })}`}</Text>
      <Text>{`springd ${spring({ frame: frame(), fps: 30, durationInFrames: 20, config: { stiffness: 100, damping: 15, overshootClamping: true } })}`}</Text>
      <Text>{`bezier ${curve(frame() / 30)} stagger ${stagger(frame(), 2)}`}</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="math" width={640} height={360} fps={30} durationInFrames={40} component={Scene} />);