import { mount } from "nsh";
import { AbsoluteFill, Composition, Marker, type MarkerKind } from "supermotion";

function MarkScene(props: { kind: MarkerKind }) {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Marker
        kind={props.kind}
        box={{ x: 100, y: 60, width: 120, height: 60 }}
        at={10}
        durationInFrames={20}
        color="#ffff00"
      />
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="marker"
    width={320}
    height={180}
    fps={30}
    durationInFrames={120}
    component={MarkScene}
    defaultProps={{ kind: "circle" }}
  />
));
