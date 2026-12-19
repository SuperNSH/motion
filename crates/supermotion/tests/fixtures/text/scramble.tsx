import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, Scramble } from "supermotion";

function Scene(props: { mode: string }) {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000", padding: 24, justifyContent: "center" }}>
      {props.mode === "plain" ? (
        <Text style={{ color: "#ffffff", fontSize: 56, fontWeight: 700 }}>Scramble ends here</Text>
      ) : (
        <Scramble fontSize={56} fontWeight={700} color="#ffffff" durationInFrames={20}>
          Scramble ends here
        </Scramble>
      )}
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="scramble"
    width={640}
    height={120}
    fps={30}
    durationInFrames={90}
    component={Scene}
    defaultProps={{ mode: "animated" }}
  />
));
