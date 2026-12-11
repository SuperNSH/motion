import { mount, View } from "nsh";
import {
  AbsoluteFill,
  Composition,
  CrossMorph,
  DeviceShowcase,
  Flip,
  Freeze,
  FocusBox,
  Loop,
  LogoGrid,
  MagicMove,
  Parallax,
  Scrolly,
  Sequence,
  ZoomTo,
} from "nsh-motion";

function Magic() {
  return (
    <AbsoluteFill>
      <MagicMove
        durationInFrames={20}
        steps={[
          {
            at: 0,
            items: {
              red: { x: 20, y: 40, width: 60, height: 60, color: "#ff0000" },
              blue: { x: 120, y: 40, width: 60, height: 60, color: "#0000ff" },
            },
          },
          {
            at: 30,
            items: {
              red: { x: 200, y: 60, width: 100, height: 80, color: "#ff0000" },
              green: { x: 20, y: 120, width: 60, height: 40, color: "#00ff00" },
            },
          },
        ]}
        render={() => <View style={{ width: "100%", height: "100%" }} />}
      />
    </AbsoluteFill>
  );
}

function Cross() {
  return (
    <CrossMorph
      from={<AbsoluteFill style={{ backgroundColor: "#ff0000" }} />}
      to={<AbsoluteFill style={{ backgroundColor: "#0000ff" }} />}
      at={10}
      durationInFrames={20}
    />
  );
}

function FlipScene() {
  return (
    <Flip
      front={<AbsoluteFill style={{ backgroundColor: "#ff0000" }} />}
      back={<AbsoluteFill style={{ backgroundColor: "#0000ff" }} />}
      at={[10]}
      durationInFrames={20}
    />
  );
}

function FlipRounded() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#ffffff" }}>
      <Flip
        front={<AbsoluteFill style={{ backgroundColor: "#ff0000" }} />}
        back={<AbsoluteFill style={{ backgroundColor: "#0000ff" }} />}
        at={[0]}
        durationInFrames={20}
        radius={40}
      />
    </AbsoluteFill>
  );
}

function Zoom() {
  return (
    <ZoomTo rect={{ x: 100, y: 60, width: 80, height: 60 }} durationInFrames={30}>
      <AbsoluteFill style={{ backgroundColor: "#404040" }}>
        <View
          style={{ position: "absolute", left: 100, top: 60, width: 80, height: 60, backgroundColor: "#ff0000" }}
        />
      </AbsoluteFill>
    </ZoomTo>
  );
}

function Focus() {
  return (
    <>
      <AbsoluteFill style={{ backgroundColor: "#ffffff" }} />
      <FocusBox
        dim={0.5}
        steps={[
          { at: 0, x: 60, y: 40, width: 100, height: 60 },
          { at: 40, x: 200, y: 40, width: 60, height: 60 },
        ]}
      />
    </>
  );
}

function ScrollScene() {
  return (
    <Scrolly anchors={[{ at: 0, y: 0 }, { at: 20, y: 40 }]} height={180} style={{ width: 320 }}>
      <View style={{ width: 320, height: 400 }}>
        <View style={{ position: "absolute", left: 40, top: 50, width: 120, height: 40, backgroundColor: "#ff0000" }} />
        <View
          style={{
            position: "absolute",
            left: 40,
            top: 300,
            width: 120,
            height: 40,
            backgroundColor: "#0000ff",
          }}
        />
      </View>
    </Scrolly>
  );
}

function ParallaxScene() {
  return (
    <Parallax
      pan={{ x: -100, y: 0 }}
      durationInFrames={20}
      layers={[
        { depth: 0, children: <AbsoluteFill style={{ backgroundColor: "#0000ff" }} /> },
        {
          depth: 1,
          children: (
          <View
            style={{
              position: "absolute",
              left: 40,
              top: 60,
              width: 60,
              height: 60,
              backgroundColor: "#ff0000",
            }}
          />
        ),
        },
        {
          depth: 0.5,
          children: (
          <View
            style={{
              position: "absolute",
              left: 160,
              top: 60,
              width: 60,
              height: 60,
              backgroundColor: "#00ff00",
            }}
          />
        ),
        },
      ]}
    />
  );
}

function Logos() {
  return (
    <LogoGrid
      columns={2}
      cellWidth={60}
      cellHeight={40}
      gap={10}
      radius={0}
      stagger={4}
      durationInFrames={10}
      items={[0, 1, 2, 3].map(() => <View style={{ width: "100%", height: "100%", backgroundColor: "#ff0000" }} />)}
    />
  );
}

function Device(props: { tiltY: number }) {
  return (
    <DeviceShowcase width={200} height={120} radius={0} tilt={{ x: 0, y: props.tiltY }} durationInFrames={10}>
      <AbsoluteFill style={{ backgroundColor: "#ff0000" }} />
    </DeviceShowcase>
  );
}

function DeviceFlat() {
  return <Device tiltY={0} />;
}

function DeviceTilt() {
  return <Device tiltY={60} />;
}

mount(() => (
  <>
    <Composition id="magic" width={320} height={180} fps={30} durationInFrames={120} component={Magic} />
    <Composition
      id="magic-sequence"
      width={320}
      height={180}
      fps={30}
      durationInFrames={120}
      component={() => <Sequence from={30}><Magic /></Sequence>}
    />
    <Composition
      id="magic-loop"
      width={320}
      height={180}
      fps={30}
      durationInFrames={120}
      component={() => <Loop durationInFrames={120}><Magic /></Loop>}
    />
    <Composition
      id="magic-freeze"
      width={320}
      height={180}
      fps={30}
      durationInFrames={120}
      component={() => <Freeze frame={20}><Magic /></Freeze>}
    />
    <Composition id="cross" width={320} height={180} fps={30} durationInFrames={120} component={Cross} />
    <Composition id="flip" width={320} height={180} fps={30} durationInFrames={120} component={FlipScene} />
    <Composition id="flip-round" width={320} height={180} fps={30} durationInFrames={120} component={FlipRounded} />
    <Composition id="zoom" width={320} height={180} fps={30} durationInFrames={120} component={Zoom} />
    <Composition id="zoom-portrait" width={180} height={320} fps={30} durationInFrames={120} component={Zoom} />
    <Composition id="focus" width={320} height={180} fps={30} durationInFrames={120} component={Focus} />
    <Composition id="scroll" width={320} height={180} fps={30} durationInFrames={120} component={ScrollScene} />
    <Composition id="parallax" width={320} height={180} fps={30} durationInFrames={120} component={ParallaxScene} />
    <Composition id="logos" width={320} height={180} fps={30} durationInFrames={120} component={Logos} />
    <Composition id="device" width={320} height={180} fps={30} durationInFrames={120} component={DeviceFlat} />
    <Composition id="device-tilt" width={320} height={180} fps={30} durationInFrames={120} component={DeviceTilt} />
  </>
));
