import { mount, Text, View } from "nsh";
import {
  AbsoluteFill,
  Badge,
  BrowserFrame,
  CallToAction,
  Chat,
  Comparison,
  Composition,
  Connector,
  Countdown,
  Cursor,
  EndScreen,
  Icon,
  LaptopFrame,
  ListReveal,
  LogoReveal,
  LowerThird,
  Marquee,
  Notification,
  PhoneFrame,
  PictureInPicture,
  ProgressBar,
  QrCode,
  QuoteCard,
  SafeArea,
  series,
  Spotlight,
  SplitScreen,
  SocialPost,
  StatCard,
  Testimonial,
  TitleCard,
  Milestones,
  Watermark,
  useCurrentFrame,
} from "supermotion";

const ACT = 32;
const QR = 40;
const END = 52;
const SPARKLE =
  "M12 2.5c.6 5.1 2.4 6.9 9.5 9.5-7.1 2.6-8.9 4.4-9.5 9.5-.6-5.1-2.4-6.9-9.5-9.5 7.1-2.6 8.9-4.4 9.5-9.5z";
const EXIT = { durationInFrames: ACT };
const SURFACE = "#111c31";
const EDGE = "#1e2d47";

const clamp01 = (value: number) => Math.min(1, Math.max(0, value));

function ActLabel(props: { number: number; text: string; length: number }) {
  const frame = useCurrentFrame();
  return (
    <View style={{ position: "absolute", left: 96, top: 60, flexDirection: "row", alignItems: "center", gap: 18 }}>
      <Text style={{ color: "#38bdf8", fontSize: 22, fontWeight: 700, letterSpacing: 3 }}>
        {String(props.number).padStart(2, "0")}
      </Text>
      <Text
        style={{
          color: "#94a3b8",
          fontSize: 22,
          fontWeight: 600,
          letterSpacing: 2,
          opacity: Math.min(clamp01((frame() - 2) / 8), clamp01((props.length - frame()) / 6)),
        }}
      >
        {props.text.toUpperCase()}
      </Text>
    </View>
  );
}

function Panel(props: { label: string; color: string }) {
  return (
    <View
      style={{
        width: "100%",
        height: "100%",
        padding: 36,
        justifyContent: "flex-end",
        borderRadius: 24,
        backgroundColor: props.color,
      }}
    >
      <Text style={{ color: "#f8fafc", fontSize: 34, fontWeight: 700 }}>{props.label}</Text>
    </View>
  );
}

function IntroAct() {
  return (
    <AbsoluteFill style={{ padding: 120, justifyContent: "center" }}>
      <ActLabel number={1} text="TitleCard · Icon" length={ACT} />
      <TitleCard
        title="Motion blocks"
        subtitle="Ready-made pieces for videos that look finished"
        eyebrow="NATIVE SHELL"
        align="left"
        {...EXIT}
      />
      <Icon path={SPARKLE} size={300} filled drawFrames={20} color="#38bdf8" style={{ position: "absolute", right: 150, top: 290 }} {...EXIT} />
    </AbsoluteFill>
  );
}

function LowerAct() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#0f1a2e" }}>
      <ActLabel number={2} text="LowerThird · Badge · SafeArea" length={ACT} />
      <SafeArea format="landscape" guides {...EXIT}>
        <LowerThird name="Ada Lovelace" title="Analytical engine, 1843" {...EXIT} />
        <View style={{ position: "absolute", right: 0, bottom: 180 }}>
          <Badge label="NEW" tone="accent" {...EXIT} />
        </View>
      </SafeArea>
    </AbsoluteFill>
  );
}

function StatAct() {
  return (
    <AbsoluteFill style={{ alignItems: "center", justifyContent: "center" }}>
      <ActLabel number={3} text="StatCard · Countdown" length={ACT} />
      <View style={{ flexDirection: "row", gap: 56, alignItems: "center" }}>
        <StatCard value={12840} suffix="+" label="Frames rendered per minute" countFrames={20} {...EXIT} />
        <StatCard value={99.9} decimals={1} suffix="%" label="Same pixels at any painter count" countFrames={20} {...EXIT} />
        <Countdown seconds={1} label="Starting" doneLabel="Go" {...EXIT} />
      </View>
    </AbsoluteFill>
  );
}

function TimelineAct() {
  return (
    <AbsoluteFill style={{ alignItems: "center", justifyContent: "center", gap: 120 }}>
      <ActLabel number={4} text="Milestones · Marquee" length={ACT} />
      <Milestones
        orientation="horizontal"
        items={[
          { label: "Plan", detail: "Scope the story", time: "Week 1" },
          { label: "Build", detail: "Compose the scenes", time: "Week 2" },
          { label: "Ship", detail: "Render the MP4", time: "Week 3" },
        ]}
        {...EXIT}
      />
      <Marquee items={["Lower thirds", "Charts", "QR codes", "Captions", "Cursors"]} speed={3} {...EXIT} />
    </AbsoluteFill>
  );
}

function QuoteAct() {
  return (
    <AbsoluteFill style={{ alignItems: "center", justifyContent: "center", flexDirection: "row", gap: 96 }}>
      <ActLabel number={5} text="QuoteCard · Testimonial" length={ACT} />
      <QuoteCard quote="Good motion design makes the invisible visible." author="Ada Lovelace" role="Motion lead" style={{ width: 1000 }} {...EXIT} />
      <Testimonial
        quote="We cut our render time and our review loop in half."
        name="Grace Hopper"
        role="Head of Video"
        rating={5}
        style={{ width: 560 }}
        {...EXIT}
      />
    </AbsoluteFill>
  );
}

function ListAct() {
  return (
    <AbsoluteFill style={{ padding: 120, justifyContent: "center" }}>
      <ActLabel number={6} text="ListReveal · CallToAction" length={ACT} />
      <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between" }}>
        <ListReveal items={["Lower thirds and titles", "Cards and stats", "Device frames"]} numbered {...EXIT} />
        <CallToAction label="Start building" url="supermotion.fyi" {...EXIT} />
      </View>
    </AbsoluteFill>
  );
}

function SocialAct() {
  return (
    <AbsoluteFill style={{ padding: 120, justifyContent: "center" }}>
      <ActLabel number={7} text="SocialPost · Chat · Notification" length={ACT} />
      <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between" }}>
        <SocialPost
          name="Ada Lovelace"
          handle="@ada"
          body="Shipping the first block library today: lower thirds, cards and frames, all from TSX."
          likes={1284}
          time="2h"
          {...EXIT}
        />
        <Chat
          messages={[
            { from: "them", text: "Can we add a lower third?" },
            { from: "me", text: "Already in the block library." },
          ]}
          {...EXIT}
        />
      </View>
      <View style={{ position: "absolute", right: 120, top: 150, width: 640 }}>
        <Notification title="Render finished" body="out.mp4 is ready: 1920x1080, 30 fps" app="Motion" {...EXIT} />
      </View>
    </AbsoluteFill>
  );
}

function DeviceAct() {
  return (
    <AbsoluteFill>
      <ActLabel number={8} text="BrowserFrame · PhoneFrame · Cursor · Connector" length={ACT} />
      <BrowserFrame url="app.example.com/checkout" style={{ position: "absolute", left: 120, top: 230, width: 1040, height: 640 }} {...EXIT}>
        <View style={{ padding: 56, gap: 24, backgroundColor: SURFACE, height: "100%" }}>
          <Text style={{ color: "#f8fafc", fontSize: 44, fontWeight: 700 }}>Checkout</Text>
          <Text style={{ color: "#94a3b8", fontSize: 26 }}>Two items · total 42.00</Text>
          <View style={{ marginTop: 20, width: 300, height: 76, borderRadius: 38, backgroundColor: "#38bdf8", alignItems: "center", justifyContent: "center" }}>
            <Text style={{ color: "#0b1220", fontSize: 28, fontWeight: 700 }}>Pay now</Text>
          </View>
        </View>
      </BrowserFrame>
      <PhoneFrame style={{ position: "absolute", right: 170, top: 200, width: 400, height: 780 }} {...EXIT}>
        <View style={{ padding: 40, gap: 18, backgroundColor: SURFACE, height: "100%" }}>
          <Text style={{ color: "#f8fafc", fontSize: 36, fontWeight: 700 }}>Receipt</Text>
          <Text style={{ color: "#94a3b8", fontSize: 24 }}>Order 1042</Text>
        </View>
      </PhoneFrame>
      <Connector from={{ x: 1180, y: 540 }} to={{ x: 1290, y: 560 }} bend={-0.3} {...EXIT} />
      <Cursor path={[{ frame: 0, x: 420, y: 760 }, { frame: 16, x: 560, y: 560 }]} clicks={[18]} {...EXIT} />
    </AbsoluteFill>
  );
}

function LaptopAct() {
  return (
    <AbsoluteFill style={{ alignItems: "center", justifyContent: "center" }}>
      <ActLabel number={9} text="LaptopFrame · PictureInPicture" length={ACT} />
      <LaptopFrame style={{ width: 1040, height: 620 }} {...EXIT}>
        <Panel label="Dashboard" color={EDGE} />
      </LaptopFrame>
      <PictureInPicture corner="bottom-right" size={0.22} inset={96} aspect={16 / 9} {...EXIT}>
        <Panel label="Speaker" color="#7c3aed" />
      </PictureInPicture>
    </AbsoluteFill>
  );
}

function CompareAct() {
  return (
    <AbsoluteFill>
      <ActLabel number={10} text="Comparison · Spotlight" length={ACT} />
      <View style={{ position: "absolute", left: 96, right: 96, top: 150, bottom: 96 }}>
        <Comparison
          before={<Panel label="Render: 14 s" color="#334155" />}
          after={<Panel label="Render: 2 s" color="#0ea5e9" />}
          labels={["Before", "After"]}
          split={(frame) => 0.2 + 0.6 * Math.min(1, frame / 24)}
          {...EXIT}
        />
      </View>
      <Spotlight x={(frame) => 700 + frame * 8} y={560} radius={220} dim={0.6} {...EXIT} />
    </AbsoluteFill>
  );
}

function SplitAct() {
  return (
    <AbsoluteFill>
      <ActLabel number={11} text="SplitScreen" length={ACT} />
      <SplitScreen
        left={<Panel label="Source clip" color="#1e3a5f" />}
        right={<Panel label="Rendered block" color="#0f766e" />}
        ratio={0.42}
        {...EXIT}
      />
    </AbsoluteFill>
  );
}

function QrAct() {
  return (
    <AbsoluteFill style={{ alignItems: "center", justifyContent: "center", flexDirection: "row", gap: 160 }}>
      <ActLabel number={12} text="LogoReveal · QrCode" length={QR} />
      <LogoReveal name="Native Shell" tagline="Motion, from TSX" style={{ width: 900 }} durationInFrames={QR} />
      <QrCode value="https://supermotion.fyi" size={320} durationInFrames={QR} />
    </AbsoluteFill>
  );
}

function EndAct() {
  return (
    <AbsoluteFill>
      <ActLabel number={13} text="EndScreen" length={END} />
      <EndScreen title="Subscribe for more" subtitle="New motion blocks every week" actions={["Watch next", "Subscribe"]} durationInFrames={END} />
    </AbsoluteFill>
  );
}

const SCENES = [
  { durationInFrames: ACT, component: IntroAct },
  { durationInFrames: ACT, component: LowerAct },
  { durationInFrames: ACT, component: StatAct },
  { durationInFrames: ACT, component: TimelineAct },
  { durationInFrames: ACT, component: QuoteAct },
  { durationInFrames: ACT, component: ListAct },
  { durationInFrames: ACT, component: SocialAct },
  { durationInFrames: ACT, component: DeviceAct },
  { durationInFrames: ACT, component: LaptopAct },
  { durationInFrames: ACT, component: CompareAct },
  { durationInFrames: ACT, component: SplitAct },
  { durationInFrames: QR, component: QrAct },
  { durationInFrames: END, component: EndAct },
];

function Reel() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1220" }}>
      {series(SCENES)}
      <Watermark text="supermotion.fyi" corner="top-right" opacity={0.6} />
      <ProgressBar position="bottom" height={6} />
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition
    id="main"
    width={1920}
    height={1080}
    fps={30}
    durationInFrames={SCENES.reduce((total, scene) => total + scene.durationInFrames, 0)}
    component={Reel}
  />
));
