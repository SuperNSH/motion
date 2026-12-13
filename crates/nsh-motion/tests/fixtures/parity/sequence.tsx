import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Sequence } from "nsh-motion";

type Props = { mode?: "layout" | "premount" };

function Box(props: { color: string }) {
  return <View style={{ width: 50, height: 50, backgroundColor: props.color }} />;
}

function Scene(props: Props) {
  if (props.mode === "premount") {
    return (
      <AbsoluteFill style={{ backgroundColor: "#000000" }}>
        <Sequence from={5} durationInFrames={5} premountFor={5} postmountFor={5}>
          <Box color="#ff0000" />
        </Sequence>
      </AbsoluteFill>
    );
  }
  return (
    <AbsoluteFill style={() => ({ backgroundColor: "#000000", flexDirection: "row" })}>
      <Sequence layout="none">
        <Box color="#ff0000" />
      </Sequence>
      <Box color="#00ff00" />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="sequence" width={200} height={100} fps={30} durationInFrames={20} component={Scene} />);
