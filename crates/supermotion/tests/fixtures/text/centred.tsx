import { mount, Text } from "nsh";
import { AbsoluteFill, AnimatedText, Composition } from "supermotion";

function Scene(props: { mode: string }) {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000", padding: 24, justifyContent: "center", alignItems: "center" }}>
      {props.mode === "plain" ? (
        <Text style={{ color: "#ffffff", fontSize: 56, fontWeight: 700, textAlign: "center" }}>{"Short\nA longer line"}</Text>
      ) : (
        <AnimatedText by="line" preset="fade" fontSize={56} fontWeight={700} color="#ffffff" textAlign="center">
          {"Short\nA longer line"}
        </AnimatedText>
      )}
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="centred"
    width={480}
    height={200}
    fps={30}
    durationInFrames={150}
    component={Scene}
    defaultProps={{ mode: "animated" }}
  />
));
