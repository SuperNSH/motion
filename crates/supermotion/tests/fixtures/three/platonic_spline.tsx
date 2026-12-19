import { mount, View } from "nsh";
import {
  Composition,
  Light,
  Mesh,
  Scene3D,
  Tube3D,
  catmullRom3,
  fitCamera,
  projectToScreen,
  useCurrentFrame,
  type Vec3,
} from "supermotion";

function assert(cond: boolean, message: string): void {
  if (!cond) throw new Error(message);
}

function assertThrows(fn: () => unknown, message: string): void {
  let threw = false;
  try {
    fn();
  } catch {
    threw = true;
  }
  assert(threw, message);
}

function nearVec3(a: Vec3, b: Vec3, eps = 1e-6): boolean {
  return Math.abs(a[0] - b[0]) <= eps && Math.abs(a[1] - b[1]) <= eps && Math.abs(a[2] - b[2]) <= eps;
}

const controls: Vec3[] = [
  [-1.5, -0.4, 0.2],
  [-0.5, 0.6, -0.3],
  [0.6, -0.2, 0.4],
  [1.5, 0.5, -0.1],
];

const openCurve = catmullRom3(controls, { segments: 8 });
assert(openCurve.length === (controls.length - 1) * 8 + 1, `openCurve length ${openCurve.length}`);
for (let i = 0; i < controls.length; i++) {
  assert(nearVec3(openCurve[i * 8], controls[i]), `openCurve passes through control ${i}`);
}
assert(JSON.stringify(openCurve) === JSON.stringify(catmullRom3(controls, { segments: 8 })), "catmullRom3 deterministic");

const loopControls: Vec3[] = [
  [1, 0, 0],
  [0, 0.4, 1],
  [-1, 0, 0],
  [0, -0.4, -1],
];
const closedCurve = catmullRom3(loopControls, { segments: 6, closed: true });
assert(closedCurve.length === loopControls.length * 6 + 1, `closedCurve length ${closedCurve.length}`);
assert(nearVec3(closedCurve[0], closedCurve[closedCurve.length - 1]), "closedCurve wraps to start");
for (let i = 0; i < loopControls.length; i++) {
  assert(nearVec3(closedCurve[i * 6], loopControls[i]), `closedCurve passes through control ${i}`);
}

assertThrows(() => catmullRom3([[0, 0, 0]]), "catmullRom3 rejects < 2 points");
assertThrows(() => catmullRom3([[0, 0, 0], [Number.NaN, 0, 0]]), "catmullRom3 rejects NaN point");
assertThrows(() => catmullRom3(controls, { segments: 0 }), "catmullRom3 rejects segments=0");
assertThrows(() => catmullRom3(controls, { segments: 2.5 }), "catmullRom3 rejects fractional segments");

const testBoxes: Array<{ min: Vec3; max: Vec3; direction?: Vec3; padding?: number }> = [
  { min: [-1.8, -0.8, -0.8], max: [1.8, 0.9, 0.8] },
  { min: [2, 1, -3], max: [5, 2.5, 1], direction: [-1, 0.5, 0.8], padding: 1.3 },
  { min: [-0.5, -0.5, -0.5], max: [0.5, 0.5, 0.5], direction: [0, 1, 0] },
];

for (const box of testBoxes) {
  const cam = fitCamera({ min: box.min, max: box.max }, { fov: 40, aspect: 320 / 240, direction: box.direction, padding: box.padding });
  const xs = [box.min[0], box.max[0]];
  const ys = [box.min[1], box.max[1]];
  const zs = [box.min[2], box.max[2]];
  for (const x of xs) {
    for (const y of ys) {
      for (const z of zs) {
        const pt = projectToScreen([x, y, z], { camera: cam, width: 320, height: 240 });
        assert(!Number.isNaN(pt.depth) && pt.depth > 0 && pt.depth < 1, `corner depth valid: ${pt.depth}`);
        assert(pt.x > 0 && pt.x < 320 && pt.y > 0 && pt.y < 240, `corner inside viewport: (${pt.x}, ${pt.y})`);
      }
    }
  }
}

const zeroCam = fitCamera({ min: [1, 2, 3], max: [1, 2, 3] });
const zeroPt = projectToScreen([1, 2, 3], { camera: zeroCam, width: 320, height: 240 });
assert(Math.abs(zeroPt.x - 160) < 1e-4 && Math.abs(zeroPt.y - 120) < 1e-4, "degenerate box centers on target");

assertThrows(() => fitCamera({ min: [Number.NaN, 0, 0], max: [1, 1, 1] }), "fitCamera rejects NaN bounds");
assertThrows(() => fitCamera({ min: [0, 0, 0], max: [1, 1, 1] }, { padding: 0 }), "fitCamera rejects padding <= 0");
assertThrows(() => fitCamera({ min: [0, 0, 0], max: [1, 1, 1] }, { direction: [0, 0, 0] }), "fitCamera rejects zero direction");
assertThrows(() => fitCamera({ min: [2, 0, 0], max: [1, 1, 1] }), "fitCamera rejects min > max");

const tubePath = catmullRom3(
  [
    [-1.4, -0.55, 0.2],
    [-0.5, -0.15, -0.2],
    [0.5, -0.55, 0.25],
    [1.4, -0.15, -0.1],
  ],
  { segments: 12 },
);

function SceneView(props: { spin?: boolean }) {
  const frame = useCurrentFrame();
  const camera = () => {
    const yaw = props.spin ? frame() * 0.25 : 0;
    return fitCamera(
      { min: [-1.8, -0.8, -0.8], max: [1.8, 0.8, 0.8] },
      { fov: 40, aspect: 320 / 240, direction: [Math.sin(yaw) * 0.8 + 0.3, 0.35, Math.cos(yaw)], padding: 1.25 },
    );
  };
  return (
    <View style={{ width: 320, height: 240, backgroundColor: "#0a0c12" }}>
      <Scene3D width={320} height={240} camera={camera} background="#0b0e16" environment="studio" shadows antialias={1}>
        <Light type="directional" position={[3, 5, 4]} intensity={2.2} />
        <Light type="ambient" intensity={0.35} />
        <Mesh geometry="tetrahedron" args={[0.45, 0]} position={[-1.2, 0.2, 0]} material={{ color: "#ef4444", roughness: 0.4 }} />
        <Mesh geometry="octahedron" args={[0.45, 1]} position={[0, 0.25, 0]} material={{ color: "#22c55e", roughness: 0.35 }} />
        <Mesh geometry="dodecahedron" args={[0.45, 0]} position={[1.2, 0.2, 0]} material={{ color: "#3b82f6", roughness: 0.35 }} />
        <Tube3D path={tubePath} radius={0.08} radialSegments={10} material={{ color: "#f59e0b", roughness: 0.3, metalness: 0.4 }} />
      </Scene3D>
    </View>
  );
}

mount(() => (
  <>
    <Composition id="platonic" width={320} height={240} fps={30} durationInFrames={1} component={SceneView} defaultProps={{ spin: false }} />
    <Composition id="platonic-spin" width={320} height={240} fps={30} durationInFrames={4} component={SceneView} defaultProps={{ spin: true }} />
  </>
));
