import { mount, Text, View } from "nsh";
import {
  AbsoluteFill,
  Audio,
  Composition,
  Loop,
  Sequence,
  crossfade,
  duck,
  interpolate,
  useCurrentFrame,
} from "supermotion";

const SECTION = 60;
const INK = "#f8fafc";
const MUTED = "#94a3b8";
const ACCENT = "#7dd3fc";
const WARM = "#fbbf24";
const TRACK = "#1e2433";
const CANVAS = "#0b0d12";

const swap = crossfade({ at: 0, duration: 30 });
const VOICE_FROM = 10;
const VOICE_TO = 58;
const bedDuck = duck({ under: [{ from: VOICE_FROM, to: VOICE_TO }], to: 0.2, fade: 6 });

function rise(progress: number): number {
  const t = Math.min(1, Math.max(0, progress));
  return 0.5 - 0.5 * Math.cos(Math.PI * t);
}

function fadeCurve(frame: number): number {
  return rise(frame / 30) * rise((SECTION - 1 - frame) / 30);
}

function reveal(frame: number): number {
  return interpolate(frame, [0, 12], [0, 1], { extrapolateLeft: "clamp", extrapolateRight: "clamp" });
}

function Caption(props: { kicker: string; code: string; note: string; frame: () => number }) {
  return (
    <View style={{ position: "absolute", left: 120, top: 110, width: 1680, gap: 16 }}>
      <Text style={{ color: ACCENT, fontSize: 26, fontWeight: 700, letterSpacing: 6, opacity: reveal(props.frame()) }}>
        {props.kicker}
      </Text>
      <Text style={{ color: INK, fontSize: 96, fontWeight: 700, opacity: reveal(props.frame()) }}>{props.code}</Text>
      <Text style={{ color: MUTED, fontSize: 32, opacity: reveal(props.frame()) }}>{props.note}</Text>
    </View>
  );
}

function Meter(props: { level: () => number; color: string }) {
  return (
    <View style={{ position: "absolute", left: 120, top: 560, width: 1680, height: 44, backgroundColor: TRACK, borderRadius: 22 }}>
      <View style={{ width: `${props.level() * 100}%`, height: 44, backgroundColor: props.color, borderRadius: 22 }} />
    </View>
  );
}

function Lamp(props: { x: number; y: number; lit: () => boolean; color: string; size: number }) {
  return (
    <View
      style={{
        position: "absolute",
        left: props.x,
        top: props.y,
        width: props.size,
        height: props.size,
        borderRadius: props.size / 2,
        backgroundColor: props.lit() ? props.color : TRACK,
      }}
    />
  );
}

function Chip(props: { x: number; y: number; text: string; color: string; lit: () => boolean; width?: number }) {
  return (
    <View
      style={{
        position: "absolute",
        left: props.x,
        top: props.y,
        width: props.width ?? undefined,
        alignItems: "center",
        paddingLeft: 26,
        paddingRight: 26,
        paddingTop: 12,
        paddingBottom: 12,
        borderRadius: 30,
        borderWidth: 2,
        borderColor: props.color,
        backgroundColor: props.lit() ? props.color : "transparent",
      }}
    >
      <Text style={{ color: props.lit() ? CANVAS : props.color, fontSize: 30, fontWeight: 600 }}>{props.text}</Text>
    </View>
  );
}

function VolumeScene(props: { frame: () => number }) {
  return (
    <AbsoluteFill>
      <Caption kicker="VOLUME" code="volume={4}" note="Up to four times the file's own level. The bar is full at 4." frame={props.frame} />
      <Meter level={() => 0.25 + 0.75 * reveal(props.frame())} color={ACCENT} />
      <View style={{ position: "absolute", left: 538, top: 552, width: 4, height: 60, backgroundColor: WARM }} />
      <Text style={{ position: "absolute", left: 520, top: 630, color: MUTED, fontSize: 26 }}>file level</Text>
      <Audio src="assets/tick.wav" volume={4} from={0} />
      <Audio src="assets/tick.wav" volume={4} from={20} />
      <Audio src="assets/tick.wav" volume={4} from={40} />
    </AbsoluteFill>
  );
}

function PanScene(props: { frame: () => number }) {
  const lit = (start: number) => () => props.frame() >= start && props.frame() < start + 14;
  return (
    <AbsoluteFill>
      <Caption kicker="PAN" code="pan={-1}  ·  0  ·  1" note="Constant power: a mono clip keeps its power at every position." frame={props.frame} />
      <Chip x={120} y={620} width={360} text="pan −1 left" color={ACCENT} lit={lit(0)} />
      <Chip x={780} y={620} width={360} text="pan 0 centre" color={WARM} lit={lit(20)} />
      <Chip x={1440} y={620} width={360} text="pan 1 right" color={ACCENT} lit={lit(40)} />
      <Audio src="assets/tick.wav" pan={-1} from={0} />
      <Audio src="assets/tick.wav" pan={0} from={20} />
      <Audio src="assets/tick.wav" pan={1} from={40} />
    </AbsoluteFill>
  );
}

function FadeScene(props: { frame: () => number }) {
  const bars = Array.from({ length: 60 }, (_, index) => index);
  return (
    <AbsoluteFill>
      <Caption kicker="FADES" code="fadeIn={30}  fadeOut={30}" note="Frames of rise and fall, folded into the clip's gain." frame={props.frame} />
      <View style={{ position: "absolute", left: 120, top: 600, width: 1680, height: 300, flexDirection: "row", alignItems: "flex-end", gap: 6 }}>
        {bars.map((index) => (
          <View
            key={index}
            style={{
              width: (1680 - 59 * 6) / 60,
              height: `${fadeCurve(index) * 100}%`,
              borderRadius: 6,
              backgroundColor: index === Math.round(props.frame()) ? WARM : ACCENT,
            }}
          />
        ))}
      </View>
      <Audio src="assets/pad.wav" fadeIn={30} fadeOut={30} from={0} />
    </AbsoluteFill>
  );
}

function CrossfadeScene(props: { frame: () => number }) {
  const columns = Array.from({ length: 30 }, (_, index) => index);
  return (
    <AbsoluteFill>
      <Caption kicker="CROSSFADE" code="crossfade({ at, duration })" note="Equal-power: two clips meet in the middle at the same level." frame={props.frame} />
      <View style={{ position: "absolute", left: 120, top: 600, width: 1680, height: 300, flexDirection: "row" }}>
        {columns.map((index) => (
          <View
            key={index}
            style={{ width: 56, height: 300, flexDirection: "row", alignItems: "flex-end", justifyContent: "center", gap: 6 }}
          >
            <View
              style={{
                width: 20,
                height: `${swap.fadeOut(index) * 100}%`,
                borderRadius: 6,
                backgroundColor: index === Math.round(props.frame()) ? WARM : MUTED,
              }}
            />
            <View
              style={{
                width: 20,
                height: `${swap.fadeIn(index) * 100}%`,
                borderRadius: 6,
                backgroundColor: index === Math.round(props.frame()) ? WARM : ACCENT,
              }}
            />
          </View>
        ))}
      </View>
      <Audio src="assets/pad.wav" volume={swap.fadeOut} from={0} />
      <Audio src="assets/pad.wav" volume={swap.fadeIn} from={0} />
    </AbsoluteFill>
  );
}

function DuckScene(props: { frame: () => number }) {
  const voiceOn = () => props.frame() >= VOICE_FROM && props.frame() < VOICE_TO;
  return (
    <AbsoluteFill>
      <Caption kicker="DUCKING" code="duck({ under, to: 0.2 })" note="The pad drops under the voice and comes back after it." frame={props.frame} />
      <Meter level={() => bedDuck(props.frame())} color={WARM} />
      <Chip x={120} y={680} text={voiceOn() ? "voice on" : "voice off"} color={ACCENT} lit={voiceOn} />
      <Audio src="assets/pad.wav" volume={bedDuck} from={0} />
      <Audio src="assets/voice.wav" from={VOICE_FROM} />
    </AbsoluteFill>
  );
}

function SpeedScene(props: { frame: () => number }) {
  const bars = Array.from({ length: 48 }, (_, index) => index);
  return (
    <AbsoluteFill>
      <Caption kicker="SPEED · PITCH · FILTERS" code="playbackRate={0.75}  pitch={-3}" note="The pitch keeps the length; the speed keeps the pitch. Needs ffmpeg." frame={props.frame} />
      <View style={{ position: "absolute", left: 120, top: 600, width: 1680, height: 240, flexDirection: "row", alignItems: "center", gap: 10 }}>
        {bars.map((index) => (
          <View
            key={index}
            style={{
              width: (1680 - 47 * 10) / 48,
              height: `${(0.25 + 0.75 * Math.abs(Math.sin(props.frame() * 0.2 + index * 0.6))) * 100}%`,
              borderRadius: 6,
              backgroundColor: index % 2 === 0 ? ACCENT : WARM,
            }}
          />
        ))}
      </View>
      <Chip x={120} y={900} width={360} text="lowpass 2000 Hz" color={ACCENT} lit={() => true} />
      <Chip x={540} y={900} width={360} text="highpass 120 Hz" color={WARM} lit={() => true} />
      <Audio src="assets/voice.wav" playbackRate={0.75} pitch={-3} lowpass={2000} highpass={120} from={0} />
    </AbsoluteFill>
  );
}

function LoopScene(props: { frame: () => number }) {
  const passes = [0, 1, 2, 3, 4, 5];
  return (
    <AbsoluteFill>
      <Caption kicker="LOOPS · LOUDNESS" code="audio={{ loudness: -14 }}" note="One clip per pass of a loop. The whole mix is normalized to -14 LUFS." frame={props.frame} />
      {passes.map((pass) => (
        <Lamp key={pass} x={120 + pass * ((1680 - 150) / 5)} y={640} size={150} color={WARM} lit={() => props.frame() >= pass * 10 && props.frame() < pass * 10 + 10} />
      ))}
      <Loop durationInFrames={10} times={6}>
        <Audio src="assets/tick.wav" from={0} />
      </Loop>
    </AbsoluteFill>
  );
}

function Progress(props: { frame: () => number }) {
  return (
    <View style={{ position: "absolute", left: 120, top: 1000, width: 1680, height: 6, backgroundColor: TRACK, borderRadius: 3 }}>
      <View style={{ width: `${(props.frame() / 420) * 100}%`, height: 6, backgroundColor: ACCENT, borderRadius: 3 }} />
    </View>
  );
}

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: CANVAS }}>
      <Sequence from={0} durationInFrames={SECTION}>
        {(frame) => <VolumeScene frame={frame} />}
      </Sequence>
      <Sequence from={60} durationInFrames={SECTION}>
        {(frame) => <PanScene frame={frame} />}
      </Sequence>
      <Sequence from={120} durationInFrames={SECTION}>
        {(frame) => <FadeScene frame={frame} />}
      </Sequence>
      <Sequence from={180} durationInFrames={SECTION}>
        {(frame) => <CrossfadeScene frame={frame} />}
      </Sequence>
      <Sequence from={240} durationInFrames={SECTION}>
        {(frame) => <DuckScene frame={frame} />}
      </Sequence>
      <Sequence from={300} durationInFrames={SECTION}>
        {(frame) => <SpeedScene frame={frame} />}
      </Sequence>
      <Sequence from={360} durationInFrames={SECTION}>
        {(frame) => <LoopScene frame={frame} />}
      </Sequence>
      <Progress frame={useCurrentFrame()} />
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="mixing"
    width={1920}
    height={1080}
    fps={30}
    durationInFrames={420}
    audio={{ loudness: -14 }}
    component={Scene}
  />
));
