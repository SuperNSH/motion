import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, Counter } from "supermotion";

function Scene(props: { mode: string }) {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000", padding: 24, justifyContent: "center" }}>
      {props.mode === "plain" ? (
        <Text style={{ color: "#ffffff", fontSize: 64, fontWeight: 700 }}>1,234,567.89</Text>
      ) : (
        <Counter to={1234567.891} decimals={2} fontSize={64} fontWeight={700} color="#ffffff" durationInFrames={60} />
      )}
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="counter"
    width={560}
    height={120}
    fps={30}
    durationInFrames={120}
    component={Scene}
    defaultProps={{ mode: "animated" }}
  />
));
