import { mount, Text, View } from "nsh";
import { AbsoluteFill, Audio, Composition, Schema, Sequence } from "supermotion";

const reelProps = Schema.object({
  label: Schema.string({ default: "first" }),
  tone: Schema.enum(["light", "dark"], { default: "light" }),
});

function Reel(props: ReturnType<typeof reelProps.parse>) {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Sequence name="Title" from={0} durationInFrames={30}>
        {() => <Text style={{ color: "#ffffff", fontSize: 40 }}>{props.label}</Text>}
      </Sequence>
      <Sequence name="Bars" from={30} durationInFrames={30}>
        {() => <View style={{ width: 160, height: 90, backgroundColor: props.tone === "light" ? "#ffffff" : "#336699" }} />}
      </Sequence>
      <Audio src="tone.wav" from={10} />
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="reel" width={320} height={180} fps={30} durationInFrames={60} component={Reel} schema={reelProps} />
));
