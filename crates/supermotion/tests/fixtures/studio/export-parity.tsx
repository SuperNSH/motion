import { Text, View } from "nsh";
import { AbsoluteFill, Sequence, Img, Arrow, Easing, Ellipse, Line, Star, Triangle, interpolate, keyframes, useCurrentFrame } from "supermotion";

const EASE = {
  linear: Easing.linear,
  easeIn: Easing.in(Easing.cubic),
  easeOut: Easing.out(Easing.cubic),
  easeInOut: Easing.inOut(Easing.cubic),
  spring: (t: number) => 1 - Math.exp(-6 * t) * Math.cos(2.5 * Math.PI * t),
};

function Layer_Title_card() {
  const frame = useCurrentFrame();
  const xAt = keyframes([{ at: 0, value: 24, easing: EASE.easeOut }, { at: 20, value: 64, easing: EASE.easeIn }, { at: 39, value: 120 }]);
  const rotationAt = keyframes([{ at: 0, value: 0 }, { at: 39, value: 360, easing: EASE.spring }]);
  const opacityAt = keyframes([{ at: 0, value: 0 }, { at: 10, value: 1, easing: EASE.easeInOut }]);
  const enter = () => interpolate(frame(), [0, 10], [0, 1], { easing: EASE.linear, extrapolateLeft: "clamp", extrapolateRight: "clamp" });
  const leave = () => 1 - interpolate(frame(), [32, 40], [0, 1], { easing: EASE.easeOut, extrapolateLeft: "clamp", extrapolateRight: "clamp" });
  return (
    <View
      style={{
        position: "absolute",
        left: xAt(frame()),
        top: 20 - (1 - leave()) * (20 + 40),
        width: 200,
        height: 40,
        opacity: opacityAt(frame()) * enter() * Math.max(0, Math.min(1, 2 * leave())),
        transform: `rotate(${rotationAt(frame())}deg)`,
        justifyContent: "center",
      }}
    >
      <Text style={{ width: 180, fontSize: 24, fontFamily: "Space Grotesk", fontWeight: 700, fontStyle: "italic", textTransform: "uppercase", textDecorationLine: "underline", letterSpacing: -0.5, lineHeight: 26.400002, textAlign: "left", color: "#ffd166", textShadow: "2px 3px 4px #000000aa" }}>{"Parity check"}</Text>
    </View>
  );
}

function Layer_Plate__glass() {
  const frame = useCurrentFrame();
  const enter = () => interpolate(frame(), [0, 12], [0, 1], { easing: EASE.easeInOut, extrapolateLeft: "clamp", extrapolateRight: "clamp" });
  const leave = () => 1 - interpolate(frame(), [32, 40], [0, 1], { easing: EASE.linear, extrapolateLeft: "clamp", extrapolateRight: "clamp" });
  const irisLeave = () => leave() * Math.hypot(60, 30);
  return (
    <View
      style={{
        position: "absolute",
        left: 12,
        top: 70,
        width: 120,
        height: 60,
        mixBlendMode: "multiply",
      }}
    >
      <View style={{ position: "absolute", left: 0, top: 0, width: 120, height: 60, clipPath: `inset(0 ${(1 - enter()) * 100}% 0 0)` }}>
          <View style={{ position: "absolute", left: 60 - irisLeave(), top: 30 - irisLeave(), borderRadius: irisLeave(), width: irisLeave() * 2, height: irisLeave() * 2, overflow: "hidden" }}>
              <View
                style={{
                  position: "absolute",
                  left: -60 + irisLeave(),
                  top: -30 + irisLeave(),
                  width: 120,
                  height: 60,
                  backgroundImage: "linear-gradient(90deg, #ff606080 0%, #6060ff 100%)",
                  borderRadius: 8,
                  borderWidth: 2,
                  borderColor: "#0b0d11",
                  backdropFilter: "blur(3px)",
                }}
              />
          </View>
        </View>
    </View>
  );
}

function Layer_Orb() {
  const frame = useCurrentFrame();
  const leave = () => 1 - interpolate(frame(), [20, 30], [0, 1], { easing: EASE.easeOut, extrapolateLeft: "clamp", extrapolateRight: "clamp" });
  const irisLeave = () => leave() * Math.hypot(40, 40);
  return (
    <View
      style={{
        position: "absolute",
        left: 170,
        top: 60,
        width: 80,
        height: 80,
        transform: `scale(0.5)`,
        filter: "blur(1.5px)",
      }}
    >
      <View style={{ position: "absolute", left: 40 - irisLeave(), top: 40 - irisLeave(), borderRadius: irisLeave(), width: irisLeave() * 2, height: irisLeave() * 2, overflow: "hidden" }}>
          <View
            style={{
              position: "absolute",
              left: -40 + irisLeave(),
              top: -40 + irisLeave(),
              width: 80,
              height: 80,
            }}
          >
            <Ellipse fill="#34d399" cx={40} cy={40} radiusX={40} radiusY={40} stroke="none" />
          </View>
      </View>
    </View>
  );
}

function Layer_Sail() {
  const frame = useCurrentFrame();
  const rotationAt = keyframes([{ at: 0, value: -15 }, { at: 30, value: 45, easing: EASE.easeInOut }]);
  return (
    <View
      style={{
        position: "absolute",
        left: 20,
        top: 140,
        width: 48,
        height: 36,
        transform: `rotate(${rotationAt(frame())}deg)`,
      }}
    >
      <Triangle fill="#a78bfa" x={0} y={0} width={48} height={36} stroke="none" />
    </View>
  );
}

function Layer___Burst() {
  const frame = useCurrentFrame();
  const scaleAt = keyframes([{ at: 0, value: 0.6, easing: EASE.spring }, { at: 20, value: 1 }]);
  const enter = () => interpolate(frame(), [0, 10], [0, 1], { easing: EASE.spring, extrapolateLeft: "clamp", extrapolateRight: "clamp" });
  const popEnter = () => 1 + 2.70158 * Math.pow(enter() - 1, 3) + 1.70158 * Math.pow(enter() - 1, 2);
  return (
    <View
      style={{
        position: "absolute",
        left: 250,
        top: 10,
        width: 60,
        height: 60,
        opacity: Math.max(0, Math.min(1, 2.5 * enter())),
        transform: `rotate(15deg) scale(${scaleAt(frame()) * popEnter()})`,
      }}
    >
      <Star fill="#f97316" cx={30} cy={30} outerRadius={30} innerRadius={10.5} points={6} stroke="none" style={{ filter: "drop-shadow(0px 2px 4px #00000080)" }} />
    </View>
  );
}

function Layer_Rule_line() {
  const frame = useCurrentFrame();
  const leave = () => 1 - interpolate(frame(), [34, 40], [0, 1], { easing: EASE.linear, extrapolateLeft: "clamp", extrapolateRight: "clamp" });
  return (
    <View
      style={{
        position: "absolute",
        left: 12,
        top: 140,
        width: 160,
        height: 8,
        opacity: Math.max(0, Math.min(1, 1.5 * leave())),
        filter: `blur(${0.5 + (1 - leave()) * 24}px)`,
      }}
    >
      <Line fill="none" from={[0, 4]} to={[160, 4]} stroke="#ffffff80" strokeWidth={3} cap="round" />
    </View>
  );
}

function Layer_Arrow() {
  const frame = useCurrentFrame();
  const enter = () => interpolate(frame(), [0, 10], [0, 1], { easing: EASE.linear, extrapolateLeft: "clamp", extrapolateRight: "clamp" });
  return (
    <View
      style={{
        position: "absolute",
        left: 190,
        top: 150,
        width: 110,
        height: 16,
      }}
    >
      <View style={{ position: "absolute", left: 0, top: 0, width: 110, height: 16, clipPath: `inset(0 ${(1 - enter()) * 100}% 0 0)` }}>
          <View
            style={{
              position: "absolute",
              left: 0,
              top: 0,
              width: 110,
              height: 16,
            }}
          >
            <Arrow fill="none" from={[0, 8]} to={[110, 8]} headLength={18} headAngle={40} stroke="#ffd166" strokeWidth={4} cap="round" join="round" />
          </View>
      </View>
    </View>
  );
}

function Layer_Logo_png() {
  const frame = useCurrentFrame();
  const enter = () => interpolate(frame(), [0, 10], [0, 1], { easing: EASE.spring, extrapolateLeft: "clamp", extrapolateRight: "clamp" });
  return (
    <View
      style={{
        position: "absolute",
        left: 262,
        top: 84 + (1 - enter()) * (180 - 84),
        width: 48,
        height: 36,
        opacity: 0.9 * Math.max(0, Math.min(1, 2 * enter())),
        overflow: "hidden",
        borderRadius: 6,
        borderWidth: 2,
        borderColor: "#ffffff40",
        justifyContent: "center",
      }}
    >
      <Img src="asset:/assets/logo.png" style={{ width: "100%", height: "100%", objectFit: "cover", borderRadius: 4 }} />
    </View>
  );
}

function Layer_Hidden_note() {
  return (
    <View
      style={{
        position: "absolute",
        display: "none",
        left: 8,
        top: 160,
        width: 120,
        height: 20,
        justifyContent: "center",
      }}
    >
      <Text style={{ fontSize: 14, fontFamily: "Inter", fontWeight: 500, lineHeight: 16.800001, textAlign: "right", color: "#ffffff" }}>{"Hidden"}</Text>
    </View>
  );
}

export function StudioOverlay() {
  return (
    <AbsoluteFill>
      <Sequence from={0} durationInFrames={40} name={"Title card"}>
        <Layer_Title_card />
      </Sequence>
      <Sequence from={0} durationInFrames={40} name={"Plate (glass)"}>
        <Layer_Plate__glass />
      </Sequence>
      <Sequence from={5} durationInFrames={30} name={"Orb"}>
        <Layer_Orb />
      </Sequence>
      <Sequence from={0} durationInFrames={40} name={"Sail"}>
        <Layer_Sail />
      </Sequence>
      <Sequence from={0} durationInFrames={40} name={"★ Burst"}>
        <Layer___Burst />
      </Sequence>
      <Sequence from={0} durationInFrames={40} name={"Rule line"}>
        <Layer_Rule_line />
      </Sequence>
      <Sequence from={0} durationInFrames={40} name={"Arrow"}>
        <Layer_Arrow />
      </Sequence>
      <Sequence from={0} durationInFrames={40} name={"Logo.png"}>
        <Layer_Logo_png />
      </Sequence>
      <Sequence from={0} durationInFrames={40} name={"Hidden note"}>
        <Layer_Hidden_note />
      </Sequence>
    </AbsoluteFill>
  );
}
