import { mount, View } from "nsh";
import { AbsoluteFill, Composition, Schema } from "supermotion";

const card = Schema.object({
  title: Schema.string({ maxLength: 40, default: "Untitled" }),
  hue: Schema.number({ min: 0, max: 360, default: 200 }),
  size: Schema.number({ min: 10, max: 400, integer: true, default: 120 }),
  visible: Schema.boolean({ default: true }),
  tone: Schema.enum(["light", "dark"], { default: "dark" }),
  accent: Schema.color({ default: "#38bdf8" }),
  tags: Schema.array(Schema.string(), { maxItems: 4, default: [] }),
  note: Schema.optional(Schema.string()),
  body: Schema.textarea({ rows: 3, default: "Line one\nLine two" }),
  caption: Schema.string({ multiline: true, default: "" }),
});

function Scene(props: { size: number; accent: string; visible: boolean }) {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      {props.visible ? <View style={{ width: props.size, height: props.size, backgroundColor: props.accent }} /> : null}
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="data" width={320} height={240} fps={30} durationInFrames={2} component={Scene} schema={card} />
));
