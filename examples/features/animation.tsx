import { mount, Text, View } from "nsh";
import {
  AbsoluteFill,
  Animate,
  Composition,
  Ease,
  Easing,
  Idle,
  Sequence,
  Stagger,
  blendColors,
  createRandom,
  fbm,
  interpolateColors,
  interpolateStyle,
  keyframes,
  measureSpring,
  noise2D,
  noise3D,
  spring,
  springPresets,
  useBaked,
  useCurrentFrame,
  wiggle,
  animatePresets,
  type AnimatePreset,
  type SpringConfig,
} from "supermotion";

const BG = "#0b0f1a";
const INK = "#e8eef8";
const MUTED = "#7b879b";
const PANEL = "#151d2e";
const TRACK = "#243049";
const CORAL = "#ff6b5e";
const BLUE = "#4ea8ff";
const GREEN = "#3ddc97";
const AMBER = "#ffb020";

const random = createRandom("reel");
const PARTICLES = random.shuffle(
  Array.from({ length: 40 }, (_, index) => ({
    index,
    x: random.int(0, 1919),
    y: random.int(0, 1079),
    size: Math.abs(random.gaussian(14, 6)) + 4,
    color: random.pick([CORAL, BLUE, GREEN, AMBER]),
  })),
);

const EASINGS: { name: string; ease: (t: number) => number }[] = [
  { name: "Easing.linear", ease: Easing.linear },
  { name: "Easing.cubic", ease: Easing.cubic },
  { name: "Ease.quart", ease: Ease.quart },
  { name: "Ease.quint", ease: Ease.quint },
  { name: "Ease.expo", ease: Ease.expo },
  { name: "Ease.back()", ease: Ease.back() },
  { name: "Ease.elastic(1)", ease: Ease.elastic(1) },
  { name: "Ease.bounce", ease: Ease.bounce },
  { name: "Ease.steps(4)", ease: Ease.steps(4) },
];

const SPRINGS: { name: string; config: SpringConfig; delay: number; velocity: number }[] = [
  { name: "springPresets.gentle", config: springPresets.gentle, delay: 0, velocity: 0 },
  { name: "springPresets.snappy", config: springPresets.snappy, delay: 0, velocity: 0 },
  { name: "springPresets.bouncy", config: springPresets.bouncy, delay: 0, velocity: 0 },
  { name: "springPresets.stiff", config: springPresets.stiff, delay: 0, velocity: 0 },
  { name: "springPresets.wobbly", config: springPresets.wobbly, delay: 0, velocity: 0 },
  { name: "bouncy, delay 12, v 3", config: springPresets.bouncy, delay: 12, velocity: 3 },
];

const PRESET_ACCENTS = [CORAL, AMBER, GREEN, BLUE];

function Heading(props: { title: string; note: string }) {
  return (
    <View style={{ position: "absolute", left: 120, top: 80, flexDirection: "column" }}>
      <Animate in="fade-right" distance={40} inFrames={18}>
        <Text style={{ color: INK, fontSize: 64, fontWeight: "700" }}>{props.title}</Text>
      </Animate>
      <Animate in="fade" delay={6} inFrames={18}>
        <Text style={{ color: MUTED, fontSize: 28, marginTop: 8 }}>{props.note}</Text>
      </Animate>
    </View>
  );
}

function Label(props: { x: number; y: number; width: number; text: string; color?: string }) {
  return (
    <Text
      style={{
        position: "absolute",
        left: props.x,
        top: props.y,
        width: props.width,
        color: props.color ?? MUTED,
        fontSize: 26,
        textAlign: "right",
      }}
    >
      {props.text}
    </Text>
  );
}

function Title() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: BG, alignItems: "center", justifyContent: "center" }}>
      {PARTICLES.map((particle) => (
        <View
          style={{
            position: "absolute",
            left: particle.x,
            top: particle.y,
            width: particle.size,
            height: particle.size,
            borderRadius: particle.size / 2,
            backgroundColor: particle.color,
            opacity: 0.15 + 0.35 * ((wiggle(frame(), { freq: 0.03, amp: 1, seed: particle.index }) + 1) / 2),
            transform: `translate(${wiggle(frame(), { freq: 0.03, amp: 60, seed: particle.index + 100 })}px, ${wiggle(frame(), { freq: 0.03, amp: 60, seed: particle.index + 200 })}px)`,
          }}
        />
      ))}
      <Animate in="zoom" inFrames={20}>
        <Text style={{ color: INK, fontSize: 200, fontWeight: "700" }}>Animation</Text>
      </Animate>
      <Animate in="fade-up" delay={14} inFrames={20}>
        <Text style={{ color: MUTED, fontSize: 36, marginTop: 16 }}>
          Easing · springs · colour spaces · 21 presets · idle loops · noise
        </Text>
      </Animate>
    </AbsoluteFill>
  );
}

function EasingAndSprings() {
  const frame = useCurrentFrame();
  const easingMoves = EASINGS.map((item) => keyframes([{ at: 0, value: 0, easing: item.ease }, { at: 60, value: 1 }]));
  const springMeasures = SPRINGS.map((item) => measureSpring({ fps: 30, config: item.config }) + item.delay);
  return (
    <AbsoluteFill style={{ backgroundColor: BG }}>
      <Heading title="Easing and springs" note="One 60-frame move per curve. Springs are closed-form and settle on their own." />
      <Label x={40} y={210} width={420} text="Easing" color={INK} />
      <Label x={1000} y={210} width={400} text="Springs" color={INK} />
      {EASINGS.map((item, index) => (
        <View style={{ position: "absolute", left: 0, top: 280 + index * 72, width: 1920, height: 60 }}>
          <Label x={40} y={14} width={420} text={item.name} />
          <View style={{ position: "absolute", left: 560, top: 28, width: 400, height: 4, backgroundColor: TRACK }} />
          <View
            style={{
              position: "absolute",
              left: 560 - 14 + easingMoves[index](frame()) * 400,
              top: 16,
              width: 28,
              height: 28,
              borderRadius: 14,
              backgroundColor: CORAL,
            }}
          />
        </View>
      ))}
      {SPRINGS.map((item, index) => (
        <View style={{ position: "absolute", left: 0, top: 280 + index * 110, width: 1920, height: 60 }}>
          <Label x={1000} y={14} width={400} text={item.name} />
          <Text style={{ position: "absolute", left: 1000, top: 46, width: 400, color: MUTED, fontSize: 22, textAlign: "right" }}>
            {`settles by frame ${springMeasures[index]}`}
          </Text>
          <View style={{ position: "absolute", left: 1440, top: 28, width: 420, height: 4, backgroundColor: TRACK }} />
          <View
            style={{
              position: "absolute",
              left: 1440 - 14 + 420 * spring({ frame: frame(), fps: 30, config: item.config, delay: item.delay, velocity: item.velocity }),
              top: 16,
              width: 28,
              height: 28,
              borderRadius: 14,
              backgroundColor: BLUE,
            }}
          />
        </View>
      ))}
    </AbsoluteFill>
  );
}

const SPACES = ["rgb", "oklab", "oklch", "hsl"] as const;
const SWATCHES = 96;
const SWATCH_WIDTH = 1340 / SWATCHES;

function ColourAndKeyframes() {
  const frame = useCurrentFrame();
  const fillWidth = keyframes([
    { at: 0, value: 0, easing: Easing.inOut(Easing.cubic) },
    { at: 150, value: 1340 },
  ]);
  const fill = keyframes([
    { at: 0, value: CORAL, easing: Easing.inOut(Easing.cubic) },
    { at: 75, value: AMBER, easing: Easing.inOut(Easing.cubic) },
    { at: 150, value: GREEN },
  ]);
  return (
    <AbsoluteFill style={{ backgroundColor: BG }}>
      <Heading title="Colour and keyframes" note="blendColors and interpolateColors in four spaces, with one shared start and end." />
      <Stagger each={6}>
        {SPACES.map((space, row) => (
          <Animate in="fade-up" distance={30} inFrames={18}>
            <View style={{ position: "absolute", left: 0, top: 240 + row * 135, width: 1920, height: 100 }}>
              <Label x={60} y={36} width={340} text={space === "rgb" ? "rgb, premultiplied" : space} />
              {Array.from({ length: SWATCHES }, (_, index) => (
                <View
                  style={{
                    position: "absolute",
                    left: 460 + index * SWATCH_WIDTH,
                    top: 0,
                    width: SWATCH_WIDTH + 0.5,
                    height: 100,
                    backgroundColor: blendColors(CORAL, BLUE, index / (SWATCHES - 1), space),
                  }}
                />
              ))}
            </View>
          </Animate>
        ))}
      </Stagger>
      <View style={{ position: "absolute", left: 460, top: 830, width: 1340, height: 20, backgroundColor: TRACK, borderRadius: 10 }} />
      <View
        style={{
          position: "absolute",
          left: 460,
          top: 830,
          width: fillWidth(frame()),
          height: 20,
          borderRadius: 10,
          backgroundColor: fill(frame()),
        }}
      />
      <View
        style={{
          position: "absolute",
          left: 445,
          top: 815,
          width: 50,
          height: 50,
          borderRadius: 25,
          backgroundColor: INK,
          translate: interpolateStyle(frame(), [0, 150], ["0px", "1340px"], { easing: Easing.inOut(Easing.cubic), extrapolateLeft: "clamp", extrapolateRight: "clamp" }),
        }}
      />
      <Label x={60} y={826} width={340} text="keyframes" color={INK} />
      <Text style={{ position: "absolute", left: 460, top: 870, color: MUTED, fontSize: 26 }}>
        {"keyframes set the width and colour; interpolateStyle moves the head with a translate string"}
      </Text>
    </AbsoluteFill>
  );
}

function PresetCard(props: { name: AnimatePreset; index: number }) {
  const column = props.index % 7;
  const row = Math.floor(props.index / 7);
  const accent = PRESET_ACCENTS[props.index % PRESET_ACCENTS.length];
  return (
    <Animate
      in={props.name}
      out={props.name}
      delay={props.index * 3}
      inFrames={20}
      outFrames={16}
      distance={50}
      style={{ position: "absolute", left: 120 + column * 250, top: 250 + row * 200 }}
    >
      <View style={{ width: 230, height: 130, backgroundColor: PANEL, borderRadius: 18, alignItems: "center", justifyContent: "center" }}>
        <View style={{ width: 56, height: 56, borderRadius: 14, backgroundColor: accent }} />
        <Text style={{ color: INK, fontSize: 24, marginTop: 14 }}>{props.name}</Text>
      </View>
    </Animate>
  );
}

function Presets() {
  return (
    <AbsoluteFill style={{ backgroundColor: BG }}>
      <Heading title="Animate presets" note={`${animatePresets.length} presets, in and out. The out animation is timed to the end of its Sequence.`} />
      {animatePresets.map((name, index) => (
        <PresetCard name={name} index={index} />
      ))}
    </AbsoluteFill>
  );
}

const IDLE_KINDS = ["pulse", "float", "spin", "shake"] as const;
const FIELD_COLUMNS = 20;
const FIELD_ROWS = 11;

function FieldCell(props: { column: number; row: number }) {
  const frame = useCurrentFrame();
  const colour = () => {
    const x = props.column * 0.12;
    const y = props.row * 0.12;
    const value = fbm(x + frame() / 60, y, { octaves: 3, seed: 5 }) + 0.3 * noise3D(x, y, frame() / 30, 9);
    return interpolateColors(value, [-0.6, 0.6], [BLUE, CORAL], { space: "oklab", extrapolateLeft: "clamp", extrapolateRight: "clamp" });
  };
  return (
    <View
      style={{
        position: "absolute",
        left: 1000 + props.column * 40,
        top: 260 + props.row * 40,
        width: 38,
        height: 38,
        borderRadius: 8,
        backgroundColor: colour(),
      }}
    />
  );
}

function IdleAndBakes() {
  const frame = useCurrentFrame();
  const ride = useBaked((local: number) => 800 * Ease.elastic(1)(Math.min(1, local / 60)), { from: 0, to: 85 });
  return (
    <AbsoluteFill style={{ backgroundColor: BG }}>
      <Heading title="Idle, baked and noise" note="Idle loops forever from the frame. useBaked samples a function once into a native curve." />
      {IDLE_KINDS.map((kind, index) => (
        <View style={{ position: "absolute", left: 120 + index * 220, top: 300, width: 180, alignItems: "center" }}>
          <Idle kind={kind}>
            <View style={{ width: 130, height: 130, borderRadius: 28, backgroundColor: PRESET_ACCENTS[index] }} />
          </Idle>
          <Text style={{ color: MUTED, fontSize: 26, marginTop: 40 }}>{`Idle kind="${kind}"`}</Text>
        </View>
      ))}
      <View style={{ position: "absolute", left: 120, top: 600, width: 820, height: 4, backgroundColor: TRACK }} />
      <View style={{ position: "absolute", left: 120, top: 582, width: 40, height: 40, borderRadius: 20, backgroundColor: AMBER, translate: [ride, 0] }} />
      <Text style={{ position: "absolute", left: 120, top: 640, color: MUTED, fontSize: 26 }}>{"useBaked(fn, { from: 0, to: 85 }) drives this dot"}</Text>
      {Array.from({ length: 22 }, (_, index) => (
        <View
          style={{
            position: "absolute",
            left: 120 + index * 36,
            top: 960 - 60 * Math.max(0.05, (noise2D(index * 0.3, frame() / 15, 2) + 1) / 2),
            width: 22,
            height: 60 * Math.max(0.05, (noise2D(index * 0.3, frame() / 15, 2) + 1) / 2),
            backgroundColor: GREEN,
            borderRadius: 4,
          }}
        />
      ))}
      <Text style={{ position: "absolute", left: 120, top: 990, color: MUTED, fontSize: 26 }}>noise2D(index, frame) drives these bars</Text>
      {Array.from({ length: FIELD_ROWS }, (_, row) =>
        Array.from({ length: FIELD_COLUMNS }, (_, column) => <FieldCell column={column} row={row} />),
      )}
    </AbsoluteFill>
  );
}

const LENGTHS = { title: 45, easing: 100, colour: 80, presets: 110, idle: 85 };

const STARTS = {
  title: 0,
  easing: LENGTHS.title,
  colour: LENGTHS.title + LENGTHS.easing,
  presets: LENGTHS.title + LENGTHS.easing + LENGTHS.colour,
  idle: LENGTHS.title + LENGTHS.easing + LENGTHS.colour + LENGTHS.presets,
};

mount(() => (
  <Composition id="features" width={1920} height={1080} fps={30} durationInFrames={STARTS.idle + LENGTHS.idle} component={() => (
    <AbsoluteFill style={{ backgroundColor: BG }}>
      <Sequence from={STARTS.title} durationInFrames={LENGTHS.title}><Title /></Sequence>
      <Sequence from={STARTS.easing} durationInFrames={LENGTHS.easing}><EasingAndSprings /></Sequence>
      <Sequence from={STARTS.colour} durationInFrames={LENGTHS.colour}><ColourAndKeyframes /></Sequence>
      <Sequence from={STARTS.presets} durationInFrames={LENGTHS.presets}><Presets /></Sequence>
      <Sequence from={STARTS.idle} durationInFrames={LENGTHS.idle}><IdleAndBakes /></Sequence>
    </AbsoluteFill>
  )} />
));
