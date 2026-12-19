import { effect, LayoutAnimation, mount, signal, View } from "nsh";
import { AbsoluteFill, Composition, useCurrentFrame } from "supermotion";

// At frame 6 the red box grows from 20 to 60 points, which pushes the green box down, and a blue box appears
// at the bottom: each change is animated over ten frames.
function Scene() {
  const frame = useCurrentFrame();
  const grown = signal(false);
  effect(() => {
    if (frame() !== 6) return;
    LayoutAnimation.configureNext({
      duration: 333,
      create: { type: "linear", property: "opacity" },
      update: { type: "linear" },
    });
    grown.set(true);
  });
  return (
    <AbsoluteFill>
      <View style={{ width: 100, height: grown() ? 60 : 20, backgroundColor: "#ff0000" }} />
      <View style={{ width: 100, height: 20, backgroundColor: "#00ff00" }} />
      {grown() && <View style={{ width: 100, height: 20, backgroundColor: "#0000ff" }} />}
    </AbsoluteFill>
  );
}

mount(() => <Composition id="layout" width={100} height={100} fps={30} durationInFrames={30} component={Scene} />);
