import { mount, Text, View } from "nsh";
import { AbsoluteFill, Composition, interpolate, ms, Sequence, seconds, spring, useCurrentFrame, useVideoConfig } from "supermotion";

const INK = "#e8eef8";
const MUTED = "#8fa0bb";
const ACCENT = "#7dd3fc";
const WARM = "#fbbf24";
const TRACK = "#1c2740";

function Opening() {
  const frame = useCurrentFrame();
  const config = useVideoConfig();
  return (
    <AbsoluteFill style={{ alignItems: "center", justifyContent: "center", backgroundColor: "#0b1020" }}>
      <Text style={{ color: INK, fontSize: 168, opacity: spring({ frame: frame(), fps: config.fps }) }}>Timing</Text>
      <Text style={{ color: MUTED, fontSize: 40, marginTop: 28, opacity: interpolate(frame(), [12, 30], [0, 1], { extrapolateLeft: "clamp", extrapolateRight: "clamp" }) }}>
        {`${(config.durationInFrames / config.fps).toFixed(1)} s: the clip's length plus 9 s, from 12 to 15 · ${config.fps} fps`}
      </Text>
    </AbsoluteFill>
  );
}

function Clock(props: { label: string; color: string; top: number }) {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill>
      <View style={{ position: "absolute", left: 160, top: props.top, width: 1600, height: 240, backgroundColor: TRACK, borderRadius: 24 }} />
      <View style={{ position: "absolute", left: 200, top: props.top + 184, width: Math.min(frame(), 280) * 5, height: 16, backgroundColor: props.color }} />
      <Text style={{ position: "absolute", left: 200, top: props.top + 20, color: props.color, fontSize: 40 }}>{props.label}</Text>
      <Text style={{ position: "absolute", left: 200, top: props.top + 56, color: INK, fontSize: 96 }}>{`local frame ${Math.floor(frame())}`}</Text>
    </AbsoluteFill>
  );
}

function Helpers() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ alignItems: "center", justifyContent: "center", backgroundColor: "#0b1020" }}>
      <Text style={{ color: INK, fontSize: 64 }}>{`seconds(2.5) = ${seconds(2.5)} frames`}</Text>
      <Text style={{ color: INK, fontSize: 64, marginTop: 20 }}>{`ms(400) = ${ms(400)} frames`}</Text>
      <View style={{ marginTop: 60, width: 900, height: 36, borderRadius: 18, backgroundColor: ACCENT, opacity: interpolate(frame(), [0, ms(400)], [0, 1], { extrapolateRight: "clamp" }) }} />
    </AbsoluteFill>
  );
}

function Closing() {
  return (
    <AbsoluteFill style={{ alignItems: "center", justifyContent: "center", backgroundColor: "#0b1020" }}>
      <Text style={{ color: WARM, fontSize: 72 }}>Each frame is a pure function of its number</Text>
    </AbsoluteFill>
  );
}

function Reel() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1020" }}>
      <Sequence from={0} durationInFrames={60}>
        <Opening />
      </Sequence>
      <Sequence from={60} durationInFrames={120} trimBefore={60} playbackRate={2}>
        <Clock label="playbackRate 2, trimBefore 60" color={ACCENT} top={200} />
        <Sequence from={120} playbackRate={0.5}>
          <Clock label="nested inside it: playbackRate 0.5" color={WARM} top={560} />
        </Sequence>
      </Sequence>
      <Sequence from={180} durationInFrames={90}>
        <Helpers />
      </Sequence>
      <Sequence from={270}>
        <Closing />
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="timing"
    width={1920}
    height={1080}
    fps={30}
    durationInFrames={360}
    defaultProps={{ clip: "../showcase/assets/tone.wav" }}
    calculateMetadata={async ({ props, media }) => {
      const clip = await media(props.clip);
      return { durationInFrames: seconds(Math.min(15, Math.max(12, Math.ceil(clip.duration) + 9)), 30) };
    }}
    component={Reel}
  />
));
