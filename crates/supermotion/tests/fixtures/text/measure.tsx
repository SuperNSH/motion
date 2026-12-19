import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, useMeasureText } from "supermotion";

function Scene(props: { mode: string }) {
  const measured = useMeasureText({ text: "Measure me", fontSize: 40, fontWeight: 700 });
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      {props.mode === "bar" ? (
        <View style={{ width: measured().width, height: 40, backgroundColor: "#ffffff" }} />
      ) : (
        <Text style={{ color: "#ffffff", fontSize: 40, fontWeight: 700 }}>Measure me</Text>
      )}
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="measure"
    width={600}
    height={60}
    fps={30}
    durationInFrames={1}
    component={Scene}
    defaultProps={{ mode: "bar" }}
  />
));
