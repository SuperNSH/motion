import { mount, Text, View } from "nsh";
import type { JSX } from "nsh";
import {
  AbsoluteFill,
  AnimatedImage,
  Composition,
  Video,
  interpolate,
  spring,
  stagger,
  useCurrentFrame,
  useMediaInfo,
  useVideoConfig,
} from "supermotion";
import clip from "./assets/clip.mp4";
import pulse from "./assets/pulse.gif";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 240;
const TILE_WIDTH = 520;
const TILE_HEIGHT = (TILE_WIDTH * 9) / 16;
const COLUMNS = [120, 700, 1280];
const ROWS = [280, 670];

const clamp01 = (value: number) => Math.min(1, Math.max(0, value));

function Header() {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const length = useMediaInfo(clip);
  const enter = () => spring({ frame: frame(), fps, durationInFrames: 34, config: { stiffness: 90, damping: 14 } });
  return (
    <View style={{ position: "absolute", left: 120, top: 80, width: 1680, gap: 16 }}>
      <Text style={{ color: "#7dd3fc", fontSize: 20, fontWeight: 600, letterSpacing: 7 }}>SUPERMOTION · VIDEO</Text>
      <Text
        style={{
          color: "#f8fafc",
          fontSize: 72,
          fontWeight: 700,
          lineHeight: 84,
          letterSpacing: -1.5,
          opacity: clamp01(enter()),
          transform: `translateY(${interpolate(enter(), [0, 1], [40, 0], { extrapolateRight: "clamp" })}px)`,
        }}
      >
        Clips that loop, reverse and change speed
      </Text>
      <Text style={{ color: "#94a3b8", fontSize: 24 }}>
        {`One TSX clip of ${(length()?.duration ?? 0).toFixed(1)} s, read with useMediaInfo; six ways to play it.`}
      </Text>
    </View>
  );
}

function Tile(props: { index: number; column: number; row: number; label: string; note: string; children: JSX.Element }) {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = () =>
    spring({ frame: frame() - stagger(props.index, 6), fps, durationInFrames: 30, config: { stiffness: 110, damping: 16 } });
  return (
    <View
      style={{
        position: "absolute",
        left: COLUMNS[props.column],
        top: ROWS[props.row],
        width: TILE_WIDTH,
        height: TILE_HEIGHT + 80,
        opacity: clamp01(enter()),
        transform: `translateY(${interpolate(enter(), [0, 1], [48, 0], { extrapolateRight: "clamp" })}px)`,
      }}
    >
      <View
        style={{
          width: TILE_WIDTH,
          height: TILE_HEIGHT,
          borderRadius: 22,
          overflow: "hidden",
          backgroundColor: "#0f172a",
          borderWidth: 1.5,
          borderColor: "#ffffff1f",
          boxShadow: "0 24px 48px #00000080",
        }}
      >
        {props.children}
      </View>
      <View style={{ marginTop: 18, flexDirection: "row", justifyContent: "space-between", alignItems: "baseline" }}>
        <Text style={{ color: "#f8fafc", fontSize: 26, fontWeight: 700 }}>{props.label}</Text>
        <Text style={{ color: "#94a3b8", fontSize: 20 }}>{props.note}</Text>
      </View>
    </View>
  );
}

function Playhead() {
  const frame = useCurrentFrame();
  return (
    <View style={{ position: "absolute", left: 120, top: 1058, width: 1680, height: 6, borderRadius: 3, backgroundColor: "#ffffff1a" }}>
      <View style={{ width: `${(frame() / DURATION) * 100}%`, height: 6, borderRadius: 3, backgroundColor: "#38bdf8" }} />
    </View>
  );
}

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundImage: "linear-gradient(160deg, #0b1020 0%, #111827 100%)" }}>
      <Header />
      <Tile index={0} column={0} row={0} label="Plain" note="its own speed, muted">
        <Video src={clip} muted />
      </Tile>
      <Tile index={1} column={1} row={0} label="Loop" note="trimEnd 1.5 s, with sound">
        <Video src={clip} loop trimEnd={1.5} volume={0.6} />
      </Tile>
      <Tile index={2} column={2} row={0} label="Reverse" note="looped backwards, 0 to 4 s">
        <Video src={clip} reverse loop trimEnd={4} muted />
      </Tile>
      <Tile index={3} column={0} row={1} label="Speed curve" note="playbackRate(frame), 0.2 to 1">
        <Video src={clip} muted playbackRate={(frame) => interpolate(frame, [0, DURATION], [0.2, 1], { extrapolateRight: "clamp" })} />
      </Tile>
      <Tile index={4} column={1} row={1} label="Freeze" note="freezeAt 3 s, then held">
        <Video src={clip} muted freezeAt={90} />
      </Tile>
      <Tile index={5} column={2} row={1} label="AnimatedImage" note="GIF delays, looped">
        <AnimatedImage src={pulse} />
      </Tile>
      <Playhead />
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="video" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} component={Scene} />
));
