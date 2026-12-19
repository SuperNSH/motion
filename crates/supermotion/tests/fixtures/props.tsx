import { mount, Text } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";

function Scene(props: { label: string }) {
  return <AbsoluteFill><Text>{`label ${props.label}`}</Text></AbsoluteFill>;
}

mount(() => (
  <Composition
    id="props"
    width={320}
    height={180}
    fps={30}
    durationInFrames={5}
    defaultProps={{ label: "default" }}
    component={Scene}
  />
));
