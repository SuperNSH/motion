import { mount, View } from "nsh";
import { AbsoluteFill, Camera, CameraLayer, Composition, KenBurns, MotionBlurTrail, Trail, cameraPath, shake, transitionSeries, useCurrentFrame } from "supermotion";

function Box(props: { left: number; top: number; size: number }) {
  return <View style={{ position: "absolute", left: props.left, top: props.top, width: props.size, height: props.size, backgroundColor: "#ffffff" }} />;
}

function Ball(props: { speed: number; top: number }) {
  const frame = useCurrentFrame();
  return <View style={{ position: "absolute", left: 0, top: props.top, width: 20, height: 20, backgroundColor: "#ffffff", transform: `translateX(${frame() * props.speed + 10}px)` }} />;
}

function Plain(props: { children?: unknown }) {
  return <AbsoluteFill style={{ backgroundColor: "#000000" }}>{props.children}</AbsoluteFill>;
}

const CAMERA_CASES = {
  "kenburns-series": () => (
    <Plain>
      {transitionSeries([
        { durationInFrames: 30, component: () => <KenBurns><Box left={20} top={20} size={40} /></KenBurns> },
        { durationInFrames: 30, component: () => <Plain /> },
      ])}
    </Plain>
  ),
  identity: () => (
    <Plain>
      <Camera>
        <CameraLayer>
          <Box left={20} top={20} size={40} />
        </CameraLayer>
      </Camera>
    </Plain>
  ),
  zoom: () => (
    <Plain>
      <Camera zoom={2}>
        <CameraLayer>
          <Box left={120} top={60} size={80} />
        </CameraLayer>
      </Camera>
    </Plain>
  ),
  "parallax-far": () => (
    <Plain>
      <Camera x={40}>
        <CameraLayer depth={2}>
          <Box left={100} top={40} size={20} />
        </CameraLayer>
      </Camera>
    </Plain>
  ),
  "parallax-near": () => (
    <Plain>
      <Camera x={40}>
        <CameraLayer depth={1}>
          <Box left={100} top={40} size={20} />
        </CameraLayer>
      </Camera>
    </Plain>
  ),
  path: () => {
    const path = cameraPath([
      { frame: 0, x: 0 },
      { frame: 40, x: 80 },
    ]);
    const frame = useCurrentFrame();
    return (
      <Plain>
        <Camera x={() => path(frame()).x}>
          <CameraLayer>
            <Box left={100} top={40} size={20} />
          </CameraLayer>
        </Camera>
      </Plain>
    );
  },
  kenburns: () => (
    <Plain>
      <KenBurns durationInFrames={60} to={{ zoom: 1.5 }}>
        <Box left={20} top={20} size={40} />
      </KenBurns>
    </Plain>
  ),
  "kenburns-root": () => (
    <Plain>
      <KenBurns to={{ zoom: 1.5 }}>
        <Box left={20} top={20} size={40} />
      </KenBurns>
    </Plain>
  ),
  shake: () => {
    const sway = shake({ seed: 3, amp: 12, freq: 0.5 });
    const frame = useCurrentFrame();
    return (
      <Plain>
        <Camera x={() => sway(frame()).x} y={() => sway(frame()).y}>
          <CameraLayer>
            <Box left={120} top={60} size={80} />
          </CameraLayer>
        </Camera>
      </Plain>
    );
  },
  trail: () => (
    <Plain>
      <Trail layers={3} lag={4}>
        {() => <Ball speed={5} top={60} />}
      </Trail>
    </Plain>
  ),
  "motion-blur": () => (
    <Plain>
      <MotionBlurTrail samples={4} shutterAngle={360}>
        {() => <Ball speed={40} top={60} />}
      </MotionBlurTrail>
    </Plain>
  ),
};

mount(() =>
  Object.entries(CAMERA_CASES).map(([id, component]) => (
    <Composition key={id} id={id} width={320} height={180} fps={30} durationInFrames={80} component={component} />
  )),
);
