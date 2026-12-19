import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, Typewriter } from "supermotion";

function Scene(props: { mode: string }) {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000", padding: 24, justifyContent: "center" }}>
      {props.mode === "plain" ? (
        <Text style={{ color: "#ffffff", fontSize: 56, fontWeight: 700 }}>Typed out slowly</Text>
      ) : (
        <Typewriter fontSize={56} fontWeight={700} color="#ffffff" speed={12} cursor={false}>
          Typed out slowly
        </Typewriter>
      )}
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="typewriter"
    width={640}
    height={120}
    fps={30}
    durationInFrames={150}
    component={Scene}
    defaultProps={{ mode: "animated" }}
  />
));
