import { mount, Text, View } from "nsh";
import type { JSX } from "nsh";
import {
  AbsoluteFill,
  BeatPulse,
  Composition,
  Spectrum,
  Waveform,
  VolumeMeter,
  interpolate,
  spring,
  useBeats,
  useCurrentFrame,
  useSilences,
  useVideoConfig,
} from "supermotion";

const SOUND = "assets/groove.m4a";
const DURATION = 300;

const clamp01 = (value: number) => Math.min(1, Math.max(0, value));

function Panel(props: {
  left: number;
  top: number;
  width: number;
  height: number;
  label: string;
  delay: number;
  children?: unknown;
}) {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = () => spring({ frame: frame() - props.delay, fps, durationInFrames: 40, config: { stiffness: 90, damping: 16 } });
  return (
    <View
      style={{
        position: "absolute",
        left: props.left,
        top: props.top,
        width: props.width,
        height: props.height,
        borderRadius: 28,
        borderWidth: 1,
        borderColor: "#1e293b",
        backgroundColor: "#0f172a",
        overflow: "hidden",
        opacity: clamp01(enter()),
        transform: `translateY(${interpolate(enter(), [0, 1], [28, 0], { extrapolateRight: "clamp" })}px)`,
      }}
    >
      <Text style={{ position: "absolute", left: 28, top: 22, color: "#94a3b8", fontSize: 20, fontWeight: 600, letterSpacing: 2 }}>
        {props.label}
      </Text>
      {props.children}
    </View>
  );
}

function Readouts() {
  const frame = useCurrentFrame();
  const beats = useBeats(SOUND);
  const silences = useSilences(SOUND, { minSeconds: 0.4 });
  return (
    <View style={{ position: "absolute", left: 230, top: 46, width: 390, height: 180 }}>
      <Text style={{ position: "absolute", left: 0, top: 0, color: "#f8fafc", fontSize: 56, fontWeight: 700, letterSpacing: -1 }}>
        {`${Math.round(beats.bpm)} BPM`}
      </Text>
      <Text style={{ position: "absolute", left: 2, top: 62, color: "#7dd3fc", fontSize: 22, fontWeight: 500 }}>
        {`beat ${beats.beatAt(frame()) + 1}`}
      </Text>
      <Text style={{ position: "absolute", left: 2, top: 98, color: "#94a3b8", fontSize: 18, fontWeight: 600, letterSpacing: 2 }}>
        VOLUME
      </Text>
      <View style={{ position: "absolute", left: 0, top: 124, width: 390, height: 16 }}>
        <VolumeMeter src={SOUND} orientation="horizontal" color="#34d399" style={{ width: 390, height: 16 }} />
      </View>
      <Text style={{ position: "absolute", left: 2, top: 150, color: "#e2e8f0", fontSize: 22, fontWeight: 500 }}>
        {`${silences().length} silence${silences().length === 1 ? "" : "s"} found`}
      </Text>
    </View>
  );
}

function Analysis() {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill style={{ backgroundColor: "#060913" }}>
      <Text style={{ position: "absolute", left: 96, top: 64, color: "#7dd3fc", fontSize: 20, fontWeight: 600, letterSpacing: 6 }}>
        SUPERMOTION · REACTING TO SOUND
      </Text>
      <Text style={{ position: "absolute", left: 96, top: 98, color: "#f8fafc", fontSize: 56, fontWeight: 700, letterSpacing: -1 }}>
        Every frame follows the sound.
      </Text>
      <Panel left={96} top={190} width={1040} height={380} label="SPECTRUM · BARS · 48 BANDS" delay={0}>
        <View style={{ position: "absolute", left: 24, top: 72 }}>
          <Spectrum src={SOUND} kind="bars" bands={48} color="#38bdf8" style={{ width: 992, height: 284 }} />
        </View>
      </Panel>
      <Panel left={1184} top={190} width={640} height={380} label="SPECTRUM · CIRCLE · 40 BANDS" delay={6}>
        <View style={{ position: "absolute", left: 150, top: 36 }}>
          <Spectrum src={SOUND} kind="circle" bands={40} color="#fbbf24" style={{ width: 340, height: 340 }} />
        </View>
      </Panel>
      <Panel left={96} top={590} width={500} height={230} label="SPECTRUM · LINE" delay={12}>
        <View style={{ position: "absolute", left: 24, top: 60 }}>
          <Spectrum src={SOUND} kind="line" bands={48} color="#f472b6" style={{ width: 452, height: 150 }} />
        </View>
      </Panel>
      <Panel left={616} top={590} width={520} height={230} label="SPECTRUM · MIRROR · 32 BANDS" delay={18}>
        <View style={{ position: "absolute", left: 24, top: 60 }}>
          <Spectrum src={SOUND} kind="mirror" bands={32} color="#a78bfa" style={{ width: 472, height: 150 }} />
        </View>
      </Panel>
      <Panel left={1184} top={590} width={640} height={230} label="BEATS · VOLUME · SILENCE" delay={24}>
        <View style={{ position: "absolute", left: 30, top: 56 }}>
          <BeatPulse src={SOUND} size={150} color="#f472b6" />
        </View>
        <Readouts />
      </Panel>
      <Panel left={96} top={840} width={1728} height={150} label="WAVEFORM · PLAYED PART IN FULL" delay={30}>
        <View style={{ position: "absolute", left: 24, top: 56 }}>
          <Waveform src={SOUND} points={240} color="#38bdf8" progress={() => frame() / DURATION} style={{ width: 1680, height: 80 }} />
        </View>
      </Panel>
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="analysis" width={1920} height={1080} fps={30} durationInFrames={DURATION} component={Analysis} />
));
