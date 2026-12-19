import { mount, Text, View } from "nsh";
import { AnimatedText, AbsoluteFill, Composition, type TextPreset } from "supermotion";

function Scene(props: { preset: string; mode: string }) {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000", padding: 24, justifyContent: "center" }}>
      <View>
        {props.mode === "plain" ? (
          <Text style={{ color: "#ffffff", fontSize: 56, fontWeight: 700 }}>Settled words</Text>
        ) : (
          <AnimatedText preset={props.preset as TextPreset} fontSize={56} fontWeight={700} color="#ffffff">
            Settled words
          </AnimatedText>
        )}
      </View>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="presets"
    width={480}
    height={160}
    fps={30}
    durationInFrames={150}
    component={Scene}
    defaultProps={{ preset: "rise", mode: "animated" }}
  />
));
