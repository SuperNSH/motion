import { mount, Text, View } from "nsh";
import {
  AbsoluteFill,
  Composition,
  Group3D,
  interpolate,
  Light,
  Line3D,
  materials,
  Mesh,
  orbit,
  projectToScreen,
  Scene3D,
  Sequence,
  Surface3D,
  Text3D,
  turntable,
  useCurrentFrame,
  type Camera3D,
  type Geometry,
  type Vec3,
} from "supermotion";

const BG = "#0b1120";
const INK = "#f1f5f9";
const MUTED = "#94a3b8";
const ACCENT = "#7dd3fc";
const WARM = "#fbbf24";
const WIDTH = 1920;
const HEIGHT = 1080;

function fadeIn(local: number, start: number): number {
  return interpolate(local, [start, start + 18], [0, 1], { extrapolateLeft: "clamp", extrapolateRight: "clamp" });
}

function Heading(props: { kicker: string; title: string; local: () => number }) {
  return (
    <View style={{ position: "absolute", left: 120, top: 84, width: 1400, opacity: fadeIn(props.local(), 0) }}>
      <Text style={{ color: ACCENT, fontSize: 30, fontWeight: 700 }}>{props.kicker}</Text>
      <Text style={{ color: INK, fontSize: 88, fontWeight: 700, marginTop: 6 }}>{props.title}</Text>
    </View>
  );
}

function Tag(props: { at: () => { x: number; y: number }; text: string; color?: string }) {
  return (
    <View style={{ position: "absolute", left: props.at().x - 240, top: props.at().y - 24, width: 480 }}>
      <Text style={{ color: props.color ?? INK, fontSize: 30, fontWeight: 600, textAlign: "center" }}>{props.text}</Text>
    </View>
  );
}

function Caption(props: { text: string; color?: string }) {
  return (
    <View style={{ position: "absolute", left: 0, right: 0, top: HEIGHT - 160, alignItems: "center" }}>
      <View style={{ backgroundColor: BG, borderRadius: 999, paddingHorizontal: 40, paddingVertical: 14 }}>
        <Text style={{ color: props.color ?? INK, fontSize: 30, fontWeight: 600 }}>{props.text}</Text>
      </View>
    </View>
  );
}

type Piece = { geometry: Geometry; args: number[]; name: string };

const PIECES: Piece[] = [
  { geometry: "box", args: [0.8, 0.8, 0.8], name: "box" },
  { geometry: "roundedBox", args: [0.8, 0.8, 0.8, 0.2], name: "roundedBox" },
  { geometry: "sphere", args: [0.5], name: "sphere" },
  { geometry: "cylinder", args: [0.4, 0.9], name: "cylinder" },
  { geometry: "cone", args: [0.45, 0.9], name: "cone" },
  { geometry: "capsule", args: [0.3, 0.6], name: "capsule" },
  { geometry: "torus", args: [0.4, 0.14], name: "torus" },
  { geometry: "icosahedron", args: [0.5, 1], name: "icosahedron" },
  { geometry: "torusKnot", args: [0.45, 0.15, 3, 2, 0.06], name: "torusKnot" },
];

const PIECE_COLORS = ["#7dd3fc", "#fbbf24", "#f472b6"];

function gridPosition(index: number): Vec3 {
  return [((index % 3) - 1) * 2.4, 0, (Math.floor(index / 3) - 1) * 2.4];
}

function Primitives() {
  const frame = useCurrentFrame();
  const camera = (): Camera3D => turntable(frame(), 360, { radius: 8, height: 2.4 });
  return (
    <AbsoluteFill>
      <Scene3D width={WIDTH} height={HEIGHT} camera={camera} environment="studio" shadows antialias={2}>
        <Light type="directional" intensity={2.2} color="#fff6ea" position={[3, 6, 4]} />
        <Light type="ambient" intensity={0.12} />
        <Mesh geometry="cylinder" args={[7, 0.05]} position={[0, -1.05, 0]} material={{ color: "#1e293b", roughness: 0.9 }} />
        {PIECES.map((piece, index) => (
          <Mesh
            geometry={piece.geometry}
            args={piece.args}
            position={gridPosition(index)}
            rotation={() => [0, frame() * 1.5 + index * 20, 0]}
            material={{ color: PIECE_COLORS[index % 3], metalness: 0.3, roughness: 0.35 }}
          />
        ))}
      </Scene3D>
      <Heading kicker="01 · Geometry" title="Primitives on a turntable" local={frame} />
      <View
        style={{
          position: "absolute",
          left: 120,
          right: 120,
          top: HEIGHT - 150,
          flexDirection: "row",
          justifyContent: "space-between",
        }}
      >
        {PIECES.map((piece) => (
          <Text style={{ color: INK, fontSize: 28, fontWeight: 600 }}>{piece.name}</Text>
        ))}
      </View>
    </AbsoluteFill>
  );
}

const PRESET_ORDER = ["chrome", "gold", "plastic", "matte", "glass"] as const;

function Materials() {
  const frame = useCurrentFrame();
  const camera: Camera3D = { position: [0, 4.6, 8.5], target: [0, 0.2, 0], fov: 32 };
  return (
    <AbsoluteFill>
      <Scene3D width={WIDTH} height={HEIGHT} camera={camera} environment="sunset" shadows antialias={2}>
        <Light type="directional" intensity={2.4} color="#ffe2c2" position={[-3, 5, 3]} />
        <Light type="point" intensity={6} color="#7dd3fc" position={[3, 2.4, 2.5]} />
        <Light type="spot" intensity={8} color="#ffffff" position={[0, 6, 3]} target={[0, 0, 0]} angle={22} />
        <Mesh geometry="plane" args={[60, 60]} position={[0, -0.9, 0]} rotation={[-90, 0, 0]} material={{ color: "#1e293b", roughness: 0.9 }} />
        {PRESET_ORDER.map((name, index) => (
          <Group3D position={[(index - 2) * 1.6, Math.sin(frame() / 14 + index) * 0.08, 0]}>
            <Mesh geometry="sphere" args={[0.62]} material={materials[name]} />
          </Group3D>
        ))}
      </Scene3D>
      <Heading kicker="02 · Materials and lights" title="Presets, lights and shadows" local={frame} />
      {PRESET_ORDER.map((name, index) => (
        <Tag at={() => projectToScreen([(index - 2) * 1.6, 1.2, 0], { camera, width: WIDTH, height: HEIGHT })} text={name} />
      ))}
    </AbsoluteFill>
  );
}

function Surfaces() {
  const frame = useCurrentFrame();
  const camera: Camera3D = { position: [4.5, 4.2, 6.5], target: [0, -0.2, 0], fov: 36 };
  return (
    <AbsoluteFill>
      <Scene3D width={WIDTH} height={HEIGHT} camera={camera} environment="night" shadows antialias={2}>
        <Light type="directional" intensity={1.6} color="#dbeafe" position={[2, 6, 4]} />
        <Surface3D
          fn={(u, v) => [u * 4 - 2, 0.5 * Math.sin(6 * u + frame() / 9) * Math.cos(5 * v), v * 4 - 2]}
          steps={56}
          colorBy="height"
          material={{ color: "#ffffff", metalness: 0.1, roughness: 0.4 }}
        />
        <Line3D
          points={() => {
            const count = Math.max(2, Math.min(240, Math.floor(frame() * 2)));
            return Array.from({ length: count }, (_, index) => {
              const t = (index / 239) * Math.PI * 6;
              return [Math.cos(t) * 2.6, -0.3 + (t / (Math.PI * 6)) * 1.0, Math.sin(t) * 2.6] as Vec3;
            });
          }}
          width={0.06}
          color={WARM}
        />
      </Scene3D>
      <Heading kicker="03 · Surfaces and lines" title="Surface3D and Line3D" local={frame} />
      <Caption text="Line3D: a helix drawn as frames pass" color={WARM} />
    </AbsoluteFill>
  );
}

function Lettering() {
  const frame = useCurrentFrame();
  const camera = (): Camera3D => orbit(frame(), { radius: 7.5, height: 1.1, speed: 0.008, start: Math.PI / 2 - 0.35 });
  return (
    <AbsoluteFill>
      <Scene3D width={WIDTH} height={HEIGHT} camera={camera} environment="studio" shadows antialias={2}>
        <Light type="directional" intensity={2.2} color="#ffffff" position={[3, 6, 4]} />
        <Light type="ambient" intensity={0.15} />
        <Group3D rotation={() => [0, Math.sin(frame() / 25) * 14, 0]}>
          <Text3D size={1.5} depth={0.42} position={[0, 0.15, 0]} material={materials.chrome}>
            NSH
          </Text3D>
          <Text3D size={0.8} depth={0.2} position={[0, -1.45, 0]} material={{ color: "#e9b44c", metalness: 1, roughness: 0.22 }}>
            Motion
          </Text3D>
        </Group3D>
      </Scene3D>
      <Heading kicker="04 · Lettering" title="Text3D from the font" local={frame} />
    </AbsoluteFill>
  );
}

function Finale() {
  const frame = useCurrentFrame();
  const camera = (): Camera3D => turntable(frame(), 90, { radius: 6.5, height: 5 });
  return (
    <AbsoluteFill>
      <Scene3D width={WIDTH} height={HEIGHT} camera={camera} environment="sunset" shadows antialias={2}>
        <Light type="directional" intensity={2.4} color="#ffe2c2" position={[-3, 5, 3]} />
        <Mesh geometry="torusKnot" args={[0.9, 0.3, 2, 3, 0.1]} position={[0, 0.3, 0]} rotation={() => [frame() * 0.8, frame() * 1.2, 0]} material={materials.gold} />
        <Mesh geometry="plane" args={[60, 60]} position={[0, -1.4, 0]} rotation={[-90, 0, 0]} material={{ color: "#1e293b", roughness: 0.9 }} />
      </Scene3D>
      <Heading kicker="05 · Camera" title="orbit() and turntable()" local={frame} />
      <Caption text="one camera per frame, read from the frame number" color={MUTED} />
    </AbsoluteFill>
  );
}

function Reel() {
  return (
    <AbsoluteFill style={{ backgroundColor: BG }}>
      <Sequence from={0} durationInFrames={90}>
        <Primitives />
      </Sequence>
      <Sequence from={90} durationInFrames={90}>
        <Materials />
      </Sequence>
      <Sequence from={180} durationInFrames={90}>
        <Surfaces />
      </Sequence>
      <Sequence from={270} durationInFrames={90}>
        <Lettering />
      </Sequence>
      <Sequence from={360} durationInFrames={90}>
        <Finale />
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="three" width={WIDTH} height={HEIGHT} fps={30} durationInFrames={450} background={BG} component={Reel} />);
