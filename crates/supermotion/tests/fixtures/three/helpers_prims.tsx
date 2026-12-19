import { mount, View } from "nsh";
import {
  AxesHelper3D,
  Composition,
  GridHelper3D,
  Light,
  Mesh,
  Scene3D,
  Tube3D,
  composeMatrix,
  cubicBezier3,
  gridInstances,
  lookAtAngles,
  ringInstances,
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

function near(a: number, b: number, eps = 1e-5): boolean {
  return Math.abs(a - b) <= eps;
}

function nearVec3(a: Vec3, b: Vec3, eps = 1e-5): boolean {
  return near(a[0], b[0], eps) && near(a[1], b[1], eps) && near(a[2], b[2], eps);
}

function forwardNegZ(rot: Vec3): Vec3 {
  const m = composeMatrix({ rotation: rot });
  return [-m[8], -m[9], -m[10]];
}

const p0: Vec3 = [-1.4, -0.3, 0.2];
const p1: Vec3 = [-0.6, 0.9, -0.4];
const p2: Vec3 = [0.6, -0.8, 0.5];
const p3: Vec3 = [1.4, 0.4, -0.2];

const defaultBezier = cubicBezier3(p0, p1, p2, p3);
assert(defaultBezier.length === 25, `default cubicBezier3 length ${defaultBezier.length}`);
assert(nearVec3(defaultBezier[0], p0), "cubicBezier3 starts at p0");
assert(nearVec3(defaultBezier[24], p3), "cubicBezier3 ends at p3");
const expectedMid: Vec3 = [
  (p0[0] + 3 * p1[0] + 3 * p2[0] + p3[0]) / 8,
  (p0[1] + 3 * p1[1] + 3 * p2[1] + p3[1]) / 8,
  (p0[2] + 3 * p1[2] + 3 * p2[2] + p3[2]) / 8,
];
assert(nearVec3(defaultBezier[12], expectedMid), "cubicBezier3 midpoint matches Bernstein formula");
assert(
  JSON.stringify(defaultBezier) === JSON.stringify(cubicBezier3(p0, p1, p2, p3)),
  "cubicBezier3 deterministic",
);

assertThrows(() => cubicBezier3([Number.NaN, 0, 0], p1, p2, p3), "cubicBezier3 rejects NaN");
assertThrows(() => cubicBezier3(p0, p1, p2, p3, 0), "cubicBezier3 rejects segments=0");
assertThrows(() => cubicBezier3(p0, p1, p2, p3, 1025), "cubicBezier3 rejects segments=1025");
assertThrows(() => cubicBezier3(p0, p1, p2, p3, 2.5), "cubicBezier3 rejects fractional segments");

const lookPairs: Array<[Vec3, Vec3]> = [
  [[0, 0, 0], [0, 0, -1]],
  [[0, 0, 0], [0, 0, 1]],
  [[0, 0, 0], [1, 0, 0]],
  [[0, 0, 0], [-1, 0, 0]],
  [[0, 0, 0], [0, 1, 0]],
  [[0, 0, 0], [0, -1, 0]],
  [[2.5, 1.2, 3.1], [-1.0, 2.8, -2.2]],
  [[-1.2, -0.5, 0.8], [0.9, -1.7, 2.4]],
];
for (const [from, to] of lookPairs) {
  const rot = lookAtAngles(from, to);
  const dir = forwardNegZ(rot);
  const dx = to[0] - from[0];
  const dy = to[1] - from[1];
  const dz = to[2] - from[2];
  const len = Math.hypot(dx, dy, dz);
  const want: Vec3 = [dx / len, dy / len, dz / len];
  const alignment = dir[0] * want[0] + dir[1] * want[1] + dir[2] * want[2];
  assert(alignment > 0.99999, `lookAtAngles(${from}, ${to}) alignment ${alignment}`);
  assert(near(rot[2], 0), "lookAtAngles keeps roll 0");
}
assertThrows(() => lookAtAngles([1, 2, 3], [1, 2, 3]), "lookAtAngles rejects identical points");
assertThrows(() => lookAtAngles([Number.NaN, 0, 0], [0, 0, -1]), "lookAtAngles rejects NaN");

const ringInst = ringInstances(8, 1.85, {
  y: -0.4,
  faceCenter: true,
  scale: [0.9, 1.1, 0.9],
  colors: ["#f43f5e", "#38bdf8"],
});
assert(ringInst.matrices.length === 8, "ringInstances matrix count");
assert(ringInst.colors?.length === 8, "ringInstances color count");
for (let i = 0; i < 8; i++) {
  const m = ringInst.matrices[i];
  const px = m[12];
  const py = m[13];
  const pz = m[14];
  assert(near(Math.hypot(px, pz), 1.85), `ringInstances[${i}] radius`);
  assert(near(py, -0.4), `ringInstances[${i}] y`);
  const negZLen = Math.hypot(m[8], m[9], m[10]);
  const dirX = -m[8] / negZLen;
  const dirZ = -m[10] / negZLen;
  const toCenterLen = Math.hypot(px, pz);
  const dotCenter = dirX * (-px / toCenterLen) + dirZ * (-pz / toCenterLen);
  assert(dotCenter > 0.9999, `ringInstances[${i}] faces center: ${dotCenter}`);
}
assertThrows(() => ringInstances(0, 1), "ringInstances rejects count=0");
assertThrows(() => ringInstances(3.5, 1), "ringInstances rejects fractional count");
assertThrows(() => ringInstances(4, 0), "ringInstances rejects radius=0");
assertThrows(() => ringInstances(4, 1, { colors: [] }), "ringInstances rejects empty colors");

const gridInst = gridInstances(2, 3, [0.55, 0.45], {
  y: 0.95,
  scale: 0.85,
  colors: ["#22c55e", "#eab308", "#3b82f6"],
});
assert(gridInst.matrices.length === 6, "gridInstances matrix count");
assert(gridInst.colors?.length === 6, "gridInstances color count");
let sumX = 0;
let sumZ = 0;
for (const m of gridInst.matrices) {
  sumX += m[12];
  sumZ += m[14];
  assert(near(m[13], 0.95), "gridInstances y");
  assert(near(m[0], 0.85) && near(m[5], 0.85) && near(m[10], 0.85), "gridInstances uniform scale");
}
assert(near(sumX, 0) && near(sumZ, 0), "gridInstances centered at origin");
assertThrows(() => gridInstances(0, 2), "gridInstances rejects rows=0");
assertThrows(() => gridInstances(2, 1.5), "gridInstances rejects fractional cols");
assertThrows(() => gridInstances(2, 2, 0), "gridInstances rejects spacing=0");
assertThrows(() => gridInstances(2, 2, [1, 0]), "gridInstances rejects zero spacing axis");

const bezierTube = cubicBezier3([-1.3, -0.2, 0.3], [-0.5, 0.85, -0.35], [0.5, -0.5, 0.35], [1.3, 0.35, -0.2], 24);

function HelpersScene(props: { spin?: boolean; bad?: string }) {
  const frame = useCurrentFrame();
  const camera = () => {
    const yaw = props.spin ? frame() * 0.25 : 0.28;
    const radius = 5.4;
    return {
      position: [Math.sin(yaw) * radius, 2.35, Math.cos(yaw) * radius] as Vec3,
      target: [0, 0.1, 0] as Vec3,
      fov: 38,
    };
  };

  return (
    <View style={{ width: 320, height: 240, backgroundColor: "#090d16" }}>
      <Scene3D width={320} height={240} camera={camera} background="#090d16" environment="studio" shadows antialias={1}>
        <Light type="directional" position={[3, 6, 4]} intensity={2.2} />
        <Light type="ambient" intensity={0.4} />
        {props.bad === "grid-size" ? (
          <GridHelper3D size={0} />
        ) : props.bad === "grid-div" ? (
          <GridHelper3D divisions={0} />
        ) : props.bad === "axes-size" ? (
          <AxesHelper3D size={-1} />
        ) : props.bad === "axes-width" ? (
          <AxesHelper3D lineWidth={0} />
        ) : (
          <>
            <GridHelper3D size={6} divisions={6} colorCenter="#38bdf8" colorGrid="#475569" lineWidth={0.04} position={[0, -0.65, 0]} />
            <AxesHelper3D size={1.2} lineWidth={0.07} position={[-1.9, -0.2, 1.0]} />
            <Mesh geometry="frustum" args={[0.45, 0.2, 0.95, 24]} position={[-1.0, 0.15, 0]} material={{ color: "#f97316", roughness: 0.35 }} />
            <Mesh geometry="frustum" args={[0.38, 0.0, 0.85, 24]} position={[0, 0.1, 0]} material={{ color: "#a855f7", roughness: 0.35 }} />
            <Mesh geometry="circle" args={[0.45, 32]} position={[1.05, 0.15, 0]} material={{ color: "#14b8a6", roughness: 0.3, doubleSided: true }} />
            <Mesh geometry="box" args={[0.16, 0.16, 0.16]} instances={ringInst} material={{ color: "#ffffff", roughness: 0.4 }} />
            <Mesh geometry="sphere" args={[0.09]} instances={gridInst} material={{ color: "#ffffff", roughness: 0.4 }} />
            <Tube3D path={bezierTube} radius={0.055} radialSegments={10} material={{ color: "#eab308", roughness: 0.3 }} />
          </>
        )}
      </Scene3D>
    </View>
  );
}

mount(() => (
  <>
    <Composition id="helpers" width={320} height={240} fps={30} durationInFrames={1} component={HelpersScene} defaultProps={{ spin: false }} />
    <Composition id="helpers-spin" width={320} height={240} fps={30} durationInFrames={4} component={HelpersScene} defaultProps={{ spin: true }} />
  </>
));
