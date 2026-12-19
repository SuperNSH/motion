import { mount, Text, View } from "nsh";
import {
  AbsoluteFill,
  Composition,
  Easing,
  Schema,
  interpolate,
  spring,
  useCurrentFrame,
  useVideoConfig,
} from "supermotion";

const card = Schema.object({
  title: Schema.string({ maxLength: 40, default: "Quarterly signal" }),
  hue: Schema.number({ min: 0, max: 360, default: 200 }),
  size: Schema.number({ min: 10, max: 400, integer: true, default: 260 }),
  visible: Schema.boolean({ default: true }),
  tone: Schema.enum(["light", "dark"], { default: "dark" }),
  accent: Schema.color({ default: "#38bdf8" }),
  tags: Schema.array(Schema.string(), { maxItems: 4, default: ["schema", "batch", "json"] }),
  note: Schema.optional(Schema.string({ maxLength: 60 })),
});

type Props = ReturnType<typeof card.parse>;

type Field = { name: string; type: string; rule: string; show: (props: Props) => string };

const FIELDS: Field[] = [
  { name: "title", type: "string", rule: "up to 40 characters", show: (props) => props.title },
  { name: "hue", type: "number", rule: "0 to 360", show: (props) => String(props.hue) },
  { name: "size", type: "integer", rule: "10 to 400", show: (props) => String(props.size) },
  { name: "visible", type: "boolean", rule: "true or false", show: (props) => String(props.visible) },
  { name: "tone", type: "enum", rule: "light or dark", show: (props) => props.tone },
  { name: "accent", type: "color", rule: "a CSS color", show: (props) => props.accent },
  { name: "tags", type: "array", rule: "up to 4 strings", show: (props) => props.tags.join(", ") },
  { name: "note", type: "optional", rule: "may be left out", show: (props) => props.note ?? "left out" },
];

const ROWS = [
  { id: "red", hue: 352, size: 180 },
  { id: "lime", hue: 96, size: 240 },
  { id: "violet", hue: 262, size: 300 },
];

function reveal(frame: number, start: number, length: number): number {
  const eased = interpolate(frame, [start, start + length], [0, 1], {
    easing: Easing.out(Easing.cubic),
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });
  return 0.2 + 0.8 * eased;
}

function hsl(hue: number, saturation: number, lightness: number): string {
  const amount = saturation * Math.min(lightness, 1 - lightness);
  const channel = (offset: number) => {
    const k = (offset + hue / 30) % 12;
    const value = lightness - amount * Math.max(-1, Math.min(k - 3, 9 - k, 1));
    return Math.round(value * 255).toString(16).padStart(2, "0");
  };
  return `#${channel(0)}${channel(8)}${channel(4)}`;
}

function Header(props: { title: string }) {
  const frame = useCurrentFrame();
  const enter = () => reveal(frame(), 0, 26);
  return (
    <View style={{ gap: 14 }}>
      <Text style={{ color: "#38bdf8", fontSize: 22, fontWeight: 600, letterSpacing: 6, opacity: enter() }}>
        SUPERMOTION · DATA
      </Text>
      <Text
        style={{
          color: "#f8fafc",
          fontSize: 96,
          fontWeight: 700,
          lineHeight: 104,
          letterSpacing: -2,
          numberOfLines: 1,
          opacity: enter(),
          transform: `translateY(${(1 - enter()) * 12}px)`,
        }}
      >
        {props.title}
      </Text>
      <Text style={{ color: "#94a3b8", fontSize: 28, lineHeight: 38, opacity: reveal(frame(), 12, 24) }}>
        One schema checks the props, fills the defaults and runs for every row.
      </Text>
    </View>
  );
}

function FieldRow(props: { index: number; field: Field; value: string }) {
  const frame = useCurrentFrame();
  const enter = () => reveal(frame(), 34 + props.index * 6, 16);
  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "center",
        height: 52,
        borderBottomWidth: 1,
        borderColor: "#ffffff14",
        opacity: enter(),
        transform: `translateX(${(1 - enter()) * 24}px)`,
      }}
    >
      <Text style={{ width: 170, color: "#7dd3fc", fontSize: 24, fontWeight: 600 }}>{props.field.name}</Text>
      <Text style={{ width: 130, color: "#a78bfa", fontSize: 22 }}>{props.field.type}</Text>
      <Text style={{ width: 280, color: "#64748b", fontSize: 22 }}>{props.field.rule}</Text>
      <Text style={{ flex: 1, color: "#f8fafc", fontSize: 24, fontWeight: 600, numberOfLines: 1 }}>{props.value}</Text>
    </View>
  );
}

function FieldTable(props: { values: Props }) {
  const frame = useCurrentFrame();
  return (
    <View style={{ width: 880, gap: 4 }}>
      <View style={{ flexDirection: "row", height: 40, alignItems: "center", opacity: reveal(frame(), 26, 12) }}>
        <Text style={{ width: 170, color: "#64748b", fontSize: 18, letterSpacing: 3 }}>FIELD</Text>
        <Text style={{ width: 130, color: "#64748b", fontSize: 18, letterSpacing: 3 }}>TYPE</Text>
        <Text style={{ width: 280, color: "#64748b", fontSize: 18, letterSpacing: 3 }}>RULE</Text>
        <Text style={{ flex: 1, color: "#64748b", fontSize: 18, letterSpacing: 3 }}>VALUE</Text>
      </View>
      {FIELDS.map((field, index) => (
        <FieldRow index={index} field={field} value={field.show(props.values)} />
      ))}
    </View>
  );
}

function Tag(props: { index: number; label: string; ink: string; accent: string }) {
  const frame = useCurrentFrame();
  const enter = () => reveal(frame(), 120 + props.index * 8, 14);
  return (
    <View
      style={{
        height: 44,
        paddingLeft: 18,
        paddingRight: 18,
        borderRadius: 22,
        justifyContent: "center",
        backgroundColor: `color-mix(in srgb, ${props.accent} 18%, transparent)`,
        borderWidth: 1,
        borderColor: props.accent,
        opacity: enter(),
        transform: `scale(${0.9 + enter() * 0.1})`,
      }}
    >
      <Text style={{ color: props.ink, fontSize: 22, fontWeight: 500, numberOfLines: 1 }}>{props.label}</Text>
    </View>
  );
}

function Stage(props: { values: Props }) {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = () => spring({ frame: frame() - 40, fps, durationInFrames: 34, config: { stiffness: 90, damping: 14 } });
  const dark = props.values.tone === "dark";
  const ink = dark ? "#f8fafc" : "#0f172a";
  const glow = () => hsl((props.values.hue + frame() * 0.6) % 360, 0.9, 0.6);
  const fill = () => reveal(frame(), 60, 60) * (props.values.size / 400);
  const side = props.values.size * Math.min(1, 240 / 400);
  return (
    <View
      style={{
        flex: 1,
        height: 488,
        padding: 36,
        borderRadius: 32,
        justifyContent: "space-between",
        backgroundColor: dark ? "#0f172a" : "#f8fafc",
        borderWidth: 1,
        borderColor: "#ffffff1f",
        boxShadow: "0 40px 80px #00000066",
        opacity: reveal(frame(), 40, 20),
        transform: `translateY(${(1 - enter()) * 60}px) scale(${0.96 + enter() * 0.04})`,
      }}
    >
      <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}>
        <Text style={{ color: ink, fontSize: 22, fontWeight: 600, letterSpacing: 4 }}>PREVIEW</Text>
        <View style={{ height: 40, paddingLeft: 16, paddingRight: 16, borderRadius: 20, justifyContent: "center", backgroundColor: "#38bdf822" }}>
          <Text style={{ color: ink, fontSize: 20, fontWeight: 600 }}>{`tone ${props.values.tone}`}</Text>
        </View>
      </View>
      <View style={{ height: 240, alignItems: "center", justifyContent: "center" }}>
        {props.values.visible ? (
          <View
            style={{
              width: side,
              height: side,
              borderRadius: 28,
              backgroundColor: props.values.accent,
              boxShadow: `0 0 90px ${glow()}aa`,
              transform: `scale(${0.8 + enter() * 0.2})`,
            }}
          />
        ) : (
          <Text style={{ color: ink, fontSize: 26 }}>hidden: visible is false</Text>
        )}
      </View>
      <View style={{ gap: 14 }}>
        <View style={{ flexDirection: "row", justifyContent: "space-between" }}>
          <Text style={{ color: ink, fontSize: 22, fontWeight: 600 }}>size</Text>
          <Text style={{ color: ink, fontSize: 22, fontWeight: 600 }}>{`${props.values.size}px`}</Text>
        </View>
        <View style={{ height: 12, borderRadius: 6, backgroundColor: "#1e293b", overflow: "hidden" }}>
          <View style={{ width: `${fill() * 100}%`, height: 12, borderRadius: 6, backgroundColor: props.values.accent }} />
        </View>
      </View>
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 12 }}>
        {props.values.tags.map((tag, index) => (
          <Tag index={index} label={tag} ink={ink} accent={props.values.accent} />
        ))}
      </View>
    </View>
  );
}

function RowTile(props: { index: number; id: string; hue: number; size: number }) {
  const frame = useCurrentFrame();
  const enter = () => reveal(frame(), 200 + props.index * 14, 22);
  const color = hsl(props.hue, 0.85, 0.6);
  return (
    <View
      style={{
        flex: 1,
        height: 124,
        padding: 24,
        borderRadius: 24,
        justifyContent: "space-between",
        backgroundColor: "#0f172a",
        borderWidth: 1,
        borderColor: "#ffffff1f",
        opacity: enter(),
        transform: `translateY(${(1 - enter()) * 30}px)`,
      }}
    >
      <View style={{ flexDirection: "row", alignItems: "center", gap: 16 }}>
        <View style={{ width: 36, height: 36, borderRadius: 12, backgroundColor: color }} />
        <Text style={{ color: "#f8fafc", fontSize: 30, fontWeight: 700 }}>{`row ${props.index + 1} · ${props.id}`}</Text>
      </View>
      <Text style={{ color: "#94a3b8", fontSize: 22 }}>{`size ${props.size} · accent ${color}`}</Text>
    </View>
  );
}

function Video(props: Props) {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill
      style={{
        backgroundColor: "#060a14",
        backgroundImage: "linear-gradient(135deg, #0b1220 0%, #060a14 60%, #04060d 100%)",
        padding: 64,
        gap: 40,
      }}
    >
      <Header title={props.title} />
      <View style={{ flexDirection: "row", gap: 48, alignItems: "flex-start" }}>
        <FieldTable values={props} />
        <Stage values={props} />
      </View>
      <View style={{ gap: 14 }}>
        <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}>
          <Text style={{ color: "#64748b", fontSize: 20, letterSpacing: 1, opacity: reveal(frame(), 190, 14) }}>
            supermotion batch rows.jsonl -o out/{"{id}"}.mp4 --json
          </Text>
          <View
            style={{
              height: 42,
              paddingLeft: 18,
              paddingRight: 18,
              borderRadius: 21,
              justifyContent: "center",
              backgroundColor: "#7f1d1d33",
              borderWidth: 1,
              borderColor: "#f8717166",
              opacity: reveal(frame(), 236, 16),
            }}
          >
            <Text style={{ color: "#fca5a5", fontSize: 20 }}>rejected: props.hue must be between 0 and 360, got 400</Text>
          </View>
        </View>
        <View style={{ flexDirection: "row", gap: 30 }}>
          {ROWS.map((row, index) => (
            <RowTile index={index} id={row.id} hue={row.hue} size={row.size} />
          ))}
        </View>
      </View>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="data" width={1920} height={1080} fps={30} durationInFrames={300} component={Video} schema={card} />
));
