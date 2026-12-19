import { mount, View } from "nsh";
import { AbsoluteFill, Composition, useKit } from "supermotion";

function Scene(props: { src?: string }) {
  const info = useKit("media-info", { src: props.src ?? "tone.wav" }, { duration: 0 });
  return (
    <AbsoluteFill>
      <View style={{ width: info().duration * 100, height: 10, backgroundColor: "#ffffff" }} />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="kit" width={320} height={20} fps={30} durationInFrames={2} component={Scene} />);
