import { mount, View } from "nsh";
import { AbsoluteFill, Composition, useSilences } from "supermotion";

type Props = { src: string };

function Scene(props: Props) {
  const silences = useSilences(props.src, { threshold: -50, minSeconds: 0.5 });
  return (
    <AbsoluteFill>
      <View style={{ width: silences().length * 50, height: 20, backgroundColor: "#ffffff" }} />
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="silences" width={320} height={20} fps={30} durationInFrames={30} component={Scene} defaultProps={{ src: "" }} />
));
