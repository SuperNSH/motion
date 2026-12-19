import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, Img, Sequence, useCurrentFrame, useVideoConfig } from "supermotion";

const PNG =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+ip1sAAAAASUVORK5CYII=";

function Inside() {
  const frame = useCurrentFrame();
  return <Text style={{ fontSize: 32, color: "#ffffff" }}>{`inside ${frame()}`}</Text>;
}

function Nested() {
  const frame = useCurrentFrame();
  return <Text style={{ fontSize: 24, color: "#ffffff" }}>{`nested ${frame()}`}</Text>;
}

function Scene(props: { label: string }) {
  const frame = useCurrentFrame();
  const config = useVideoConfig();
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Text style={{ fontSize: 48, color: "#ffffff" }}>{`${props.label} frame ${frame()} of ${config.durationInFrames}`}</Text>
      <Sequence from={10} durationInFrames={20}>
        <Inside />
        <Sequence from={5} durationInFrames={5}>
          <Nested />
        </Sequence>
      </Sequence>
      <Img src={PNG} style={{ width: 32, height: 32 }} />
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="main"
    width={640}
    height={360}
    fps={30}
    durationInFrames={60}
    defaultProps={{ label: "hello" }}
    component={Scene}
  />
));