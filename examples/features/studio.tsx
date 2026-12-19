import { mount, Text, View } from "nsh";
import { AbsoluteFill, Audio, Composition, Easing, Schema, Sequence, interpolate } from "supermotion";

const FPS = 30;
const DURATION = 420;
const TRACK_LEFT = 480;
const TRACK_WIDTH = 1240;
const BAR_COUNT = 40;
const PLAYHEAD_WIDTH = 1200;
const NOTE = "Every value on this card is a prop. Change one in the form and the picture updates at once.";
const ROW_NAMES = ["Intro", "Rows", "Sound", "Playhead", "Outro", "Music"];
const SCENES = {
  intro: { from: 0, length: 90 },
  rows: { from: 75, length: 120 },
  sound: { from: 180, length: 75 },
  playhead: { from: 255, length: 75 },
  outro: { from: 330, length: 90 },
};

const studioProps = Schema.object({
  title: Schema.string({ maxLength: 32, default: "Studio" }),
  accent: Schema.color({ default: "#7aa2ff" }),
  rows: Schema.number({ min: 3, max: 6, integer: true, default: 6 }),
  speed: Schema.number({ min: 0.5, max: 2, default: 1 }),
  tone: Schema.enum(["calm", "bold"], { default: "calm" }),
  captions: Schema.boolean({ default: true }),
  tags: Schema.array(Schema.string({ maxLength: 16 }), { maxItems: 5, default: ["tracks", "sound", "seek"] }),
  note: Schema.optional(Schema.string({ maxLength: 96 })),
});

type StudioProps = ReturnType<typeof studioProps.parse>;
type Palette = { ground: string; ink: string; muted: string; track: string };

const PALETTES: Record<"calm" | "bold", Palette> = {
  calm: { ground: "#0b1020", ink: "#e8edf7", muted: "#7f8aa3", track: "#1b2236" },
  bold: { ground: "#08080d", ink: "#ffffff", muted: "#9b9fb3", track: "#1c1c2a" },
};

function progress(frame: number, from: number, to: number): number {
  return interpolate(frame, [from, to], [0, 1], { extrapolateLeft: "clamp", extrapolateRight: "clamp" });
}

function settle(frame: number, from: number, to: number): number {
  return Easing.inOut(Easing.cubic)(progress(frame, from, to));
}

function Caption(props: { show: boolean; text: string; color: string }) {
  if (!props.show) return null;
  return (
    <View style={{ position: "absolute", left: 96, bottom: 64 }}>
      <Text style={{ color: props.color, fontSize: 24, fontWeight: 600, letterSpacing: 1 }}>{props.text}</Text>
    </View>
  );
}

function sceneCaption(name: string, scene: { from: number; length: number }): string {
  return name + " · frames " + scene.from + " to " + (scene.from + scene.length) + " · " + (scene.from / FPS).toFixed(1) + " s";
}

function titleSize(title: string): number {
  return Math.min(168, Math.floor(2800 / Math.max(1, title.length)));
}

function Intro(props: { frame: () => number; title: string; accent: string; palette: Palette; show: boolean }) {
  return (
    <AbsoluteFill style={{ alignItems: "center", justifyContent: "center", gap: 22 }}>
      <Caption show={props.show} text={sceneCaption("Intro", SCENES.intro)} color={props.palette.muted} />
      <Text style={{ color: props.accent, fontSize: 26, fontWeight: 700, letterSpacing: 8, opacity: settle(props.frame(), 0, 16) }}>
        NATIVE SHELL STUDIO
      </Text>
      <Text
        style={{
          color: props.palette.ink,
          fontSize: titleSize(props.title),
          fontWeight: 700,
          letterSpacing: -4,
          opacity: settle(props.frame(), 6, 30),
          transform: "translateY(" + (1 - settle(props.frame(), 6, 30)) * 40 + "px)",
        }}
      >
        {props.title}
      </Text>
      <View style={{ width: 280 * settle(props.frame(), 18, 48), height: 4, backgroundColor: props.accent, borderRadius: 2 }} />
      <Text style={{ color: props.palette.muted, fontSize: 30, opacity: settle(props.frame(), 36, 60) }}>
        Timeline, sound and props in one preview
      </Text>
    </AbsoluteFill>
  );
}

function Rows(props: { frame: () => number; accent: string; palette: Palette; rows: number; speed: number; show: boolean }) {
  const names = ROW_NAMES.slice(0, props.rows);
  const rowHeight = 92;
  const top = 250;
  return (
    <AbsoluteFill>
      <Caption show={props.show} text={sceneCaption("Rows", SCENES.rows)} color={props.palette.muted} />
      <Text style={{ position: "absolute", left: 96, top: 120, color: props.palette.ink, fontSize: 60, fontWeight: 700 }}>
        One row per sequence
      </Text>
      {names.map((name, index) => {
        const span = index === 5 ? { from: 0, to: 420 } : { from: index * 60, to: index * 60 + 150 };
        const rowTop = top + index * rowHeight;
        return (
          <View style={{ position: "absolute", left: 0, top: rowTop, width: 1920, height: rowHeight - 14 }}>
            <Text style={{ position: "absolute", left: 96, top: 22, color: props.palette.muted, fontSize: 26, fontWeight: 600 }}>
              {name}
            </Text>
            <View
              style={{
                position: "absolute",
                left: TRACK_LEFT + (span.from / DURATION) * TRACK_WIDTH,
                top: 14,
                width: ((span.to - span.from) / DURATION) * TRACK_WIDTH,
                height: 42,
                borderRadius: 10,
                backgroundColor: props.accent,
                opacity: 0.25 + 0.6 * settle(props.frame(), index * 6, index * 6 + 16),
              }}
            />
          </View>
        );
      })}
      <View
        style={{
          position: "absolute",
          left: TRACK_LEFT + (Math.min(SCENES.rows.from + props.frame() * props.speed, DURATION) / DURATION) * TRACK_WIDTH,
          top: 210,
          width: 3,
          height: names.length * rowHeight + 30,
          backgroundColor: props.accent,
        }}
      />
    </AbsoluteFill>
  );
}

function barHeight(index: number, frame: number): number {
  const wave = 0.5 + 0.5 * Math.sin(index * 0.55 + frame * 0.22);
  const swell = 0.6 + 0.4 * Math.sin(index * 0.21 - frame * 0.09);
  return 40 + 300 * wave * swell;
}

function Sound(props: { frame: () => number; accent: string; palette: Palette; show: boolean }) {
  const bars = Array.from({ length: BAR_COUNT }, (_, index) => index);
  return (
    <AbsoluteFill style={{ alignItems: "center", justifyContent: "center", gap: 48 }}>
      <Caption show={props.show} text={sceneCaption("Sound", SCENES.sound)} color={props.palette.muted} />
      <Text style={{ color: props.palette.ink, fontSize: 60, fontWeight: 700 }}>Sound plays with the picture</Text>
      <View style={{ flexDirection: "row", alignItems: "center", gap: 10, height: 360 }}>
        {bars.map((index) => (
          <View
            style={{
              width: 24,
              height: barHeight(index, props.frame()),
              borderRadius: 6,
              backgroundColor: index % 2 === 0 ? props.accent : props.palette.muted,
            }}
          />
        ))}
      </View>
      <Audio src="assets/tick.wav" from={0} />
      <Audio src="assets/tick.wav" from={30} />
      <Audio src="assets/tick.wav" from={60} />
    </AbsoluteFill>
  );
}

function Playhead(props: { frame: () => number; accent: string; palette: Palette; show: boolean }) {
  const ticks = Array.from({ length: 10 }, (_, index) => index * 10);
  const x = (frame: number) => 360 + (frame / 90) * PLAYHEAD_WIDTH;
  return (
    <AbsoluteFill>
      <Caption show={props.show} text={sceneCaption("Playhead", SCENES.playhead)} color={props.palette.muted} />
      <Text style={{ position: "absolute", left: 96, top: 140, color: props.palette.ink, fontSize: 60, fontWeight: 700 }}>
        The playhead
      </Text>
      {ticks.map((frame) => (
        <View style={{ position: "absolute", left: x(frame), top: 430, width: 2, height: 46, backgroundColor: props.palette.muted }} />
      ))}
      <View style={{ position: "absolute", left: 360, top: 476, width: PLAYHEAD_WIDTH, height: 2, backgroundColor: props.palette.track }} />
      <View style={{ position: "absolute", left: x(props.frame()) - 2, top: 360, width: 4, height: 180, backgroundColor: props.accent }} />
      <Text style={{ position: "absolute", left: 360, top: 520, color: props.palette.muted, fontSize: 26 }}>frame 0</Text>
      <Text style={{ position: "absolute", left: 360 + PLAYHEAD_WIDTH - 110, top: 520, color: props.palette.muted, fontSize: 26 }}>frame 90</Text>
      <Text style={{ position: "absolute", left: 360 + PLAYHEAD_WIDTH / 2 - 180, top: 300, color: props.accent, fontSize: 34, fontWeight: 700 }}>
        {"frame " + Math.floor(props.frame()) + "  ·  " + (props.frame() / FPS).toFixed(2) + " s"}
      </Text>
    </AbsoluteFill>
  );
}

function Outro(props: { frame: () => number; tags: string[]; note: string; palette: Palette; accent: string; show: boolean }) {
  return (
    <AbsoluteFill style={{ alignItems: "center", justifyContent: "center", gap: 40, opacity: 1 - settle(props.frame(), 75, 90) }}>
      <Caption show={props.show} text={sceneCaption("Outro", SCENES.outro)} color={props.palette.muted} />
      <View style={{ flexDirection: "row", gap: 16 }}>
        {props.tags.map((tag, index) => (
          <View
            style={{
              paddingLeft: 26,
              paddingRight: 26,
              height: 64,
              borderRadius: 32,
              justifyContent: "center",
              borderWidth: 2,
              borderColor: props.accent,
              opacity: settle(props.frame(), index * 10, index * 10 + 16),
            }}
          >
            <Text style={{ color: props.palette.ink, fontSize: 30, fontWeight: 600 }}>{tag}</Text>
          </View>
        ))}
      </View>
      <Text style={{ color: props.palette.muted, fontSize: 32, opacity: settle(props.frame(), 30, 48) }}>{props.note}</Text>
    </AbsoluteFill>
  );
}

function Reel(props: StudioProps) {
  const palette = props.tone === "bold" ? PALETTES.bold : PALETTES.calm;
  return (
    <AbsoluteFill style={{ backgroundColor: palette.ground }}>
      <Audio src="assets/groove.m4a" volume={0.35} />
      <Sequence name="Intro" from={SCENES.intro.from} durationInFrames={SCENES.intro.length}>
        {(frame) => <Intro frame={frame} title={props.title} accent={props.accent} palette={palette} show={props.captions} />}
      </Sequence>
      <Sequence name="Rows" from={SCENES.rows.from} durationInFrames={SCENES.rows.length}>
        {(frame) => <Rows frame={frame} accent={props.accent} palette={palette} rows={props.rows} speed={props.speed} show={props.captions} />}
      </Sequence>
      <Sequence name="Sound" from={SCENES.sound.from} durationInFrames={SCENES.sound.length}>
        {(frame) => <Sound frame={frame} accent={props.accent} palette={palette} show={props.captions} />}
      </Sequence>
      <Sequence name="Playhead" from={SCENES.playhead.from} durationInFrames={SCENES.playhead.length}>
        {(frame) => <Playhead frame={frame} accent={props.accent} palette={palette} show={props.captions} />}
      </Sequence>
      <Sequence name="Outro" from={SCENES.outro.from} durationInFrames={SCENES.outro.length}>
        {(frame) => <Outro frame={frame} tags={props.tags} note={props.note ?? NOTE} palette={palette} accent={props.accent} show={props.captions} />}
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="studio" width={1920} height={1080} fps={30} durationInFrames={420} component={Reel} schema={studioProps} />
));
