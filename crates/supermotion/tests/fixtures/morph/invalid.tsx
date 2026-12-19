import { mount, View } from "nsh";
import {
  Composition,
  CountFlip,
  CrossMorph,
  FocusBox,
  Marker,
  MagicMove,
  Scrolly,
  TextMorph,
} from "supermotion";

function Invalid(props: { case: string }) {
  if (props.case === "steps") {
    return (
      <MagicMove
        steps={[
          { at: 0, items: {} },
          { at: 30, items: {} },
          { at: 10, items: {} },
        ]}
        render={() => <View />}
      />
    );
  }
  if (props.case === "first") {
    return <MagicMove steps={[{ at: 5, items: {} }]} render={() => <View />} />;
  }
  if (props.case === "render") {
    return <MagicMove steps={[{ at: 0, items: {} }]} render={undefined as never} />;
  }
  if (props.case === "color") {
    return (
      <MagicMove
        steps={[{ at: 0, items: { red: { x: 0, y: 0, width: 10, height: 10, color: "nope" } } }]}
        render={() => <View />}
      />
    );
  }
  if (props.case === "match") {
    return <TextMorph texts={["a", "b"]} at={[0, 10]} match={"line" as "char"} />;
  }
  if (props.case === "count") {
    return <TextMorph texts={["a", "b"]} at={[0]} />;
  }
  if (props.case === "first-text") {
    return <TextMorph texts={["a", "b"]} at={[3, 10]} />;
  }
  if (props.case === "element") {
    return <CrossMorph from={undefined as never} to={<View />} at={0} />;
  }
  if (props.case === "entry") {
    return <FocusBox steps={[null as never]} />;
  }
  if (props.case === "count-limit") {
    return <CountFlip to={1e21} />;
  }
  if (props.case === "kind") {
    return <Marker kind={"circel" as "circle"} box={{ x: 0, y: 0, width: 10, height: 10 }} />;
  }
  return (
    <Scrolly anchors={[]} height={100}>
      <View />
    </Scrolly>
  );
}

mount(() => (
  <Composition
    id="invalid"
    width={320}
    height={180}
    fps={30}
    durationInFrames={30}
    component={Invalid}
    defaultProps={{ case: "steps" }}
  />
));
