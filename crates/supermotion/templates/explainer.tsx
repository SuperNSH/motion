import { mount, Text, View } from "nsh";
import {
  AbsoluteFill,
  BrowserFrame,
  Composition,
  Cursor,
  EndScreen,
  Milestones,
  ProgressBar,
  Sequence,
  TitleCard,
  Watermark,
  useCurrentFrame,
  useVideoConfig,
  stylePresets,
  ThemeProvider,
  type StyleId,
} from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 420;

const STYLE: StyleId = "atelier-bloom";
const S = stylePresets[STYLE];

const BACKGROUND = S.palette.ground;
const PAGE = S.palette.surface;
const INK = S.palette.ink;
const MUTED = S.palette.inkMuted;
const ACCENT = S.palette.accent;
const PAID = S.palette.status.positive;
const DISPLAY = S.typography.displayFamily;
const TITLE_FRAMES = 90;
const STEPS_FRAMES = 90;
const BROWSER_FRAMES = 120;
const END_FRAMES = 120;
const STEPS_FROM = TITLE_FRAMES;
const BROWSER_FROM = STEPS_FROM + STEPS_FRAMES;
const END_FROM = BROWSER_FROM + BROWSER_FRAMES;
const CLICK_FRAME = 30;

const STEPS = [
  { label: "Write", detail: "Describe the scene in TSX", time: "Step 1" },
  { label: "Render", detail: "Each frame is a pure function of its number", time: "Step 2" },
  { label: "Encode", detail: "Pixels become an MP4 on your machine", time: "Step 3" },
];
const ORDER = [
  { item: "Starter plan", price: "$12" },
  { item: "Render credits", price: "$30" },
];

function PayButton() {
  const frame = useCurrentFrame();
  const paid = () => frame() >= CLICK_FRAME;
  return (
    <View style={{ alignItems: "center" }}>
      <View style={{ paddingLeft: 64, paddingRight: 64, paddingTop: 22, paddingBottom: 22, borderRadius: S.surface.radiusMd, backgroundColor: paid() ? PAID : ACCENT }}>
        <Text style={{ color: S.palette.accentInk, fontFamily: S.typography.bodyFamily, fontSize: 40, fontWeight: 700 }}>{paid() ? "Paid" : "Pay now"}</Text>
      </View>
    </View>
  );
}

function Checkout() {
  return (
    <AbsoluteFill style={{ backgroundColor: PAGE, padding: 72, flexDirection: "column", justifyContent: "center", gap: 36 }}>
      <Text style={{ color: INK, fontFamily: DISPLAY, fontSize: 52, fontWeight: S.typography.displayWeight }}>Checkout</Text>
      {ORDER.map((line) => (
        <View style={{ flexDirection: "row", justifyContent: "space-between" }}>
          <Text style={{ color: MUTED, fontSize: 36, fontWeight: 500 }}>{line.item}</Text>
          <Text style={{ color: INK, fontSize: 36, fontWeight: 700 }}>{line.price}</Text>
        </View>
      ))}
      <PayButton />
    </AbsoluteFill>
  );
}

function Video() {
  const { width, height } = useVideoConfig();
  const portrait = height > width;
  const unit = Math.min(width, height) / 1080;
  return (
    <AbsoluteFill style={{ backgroundColor: BACKGROUND }}>
      <Sequence from={0} durationInFrames={TITLE_FRAMES}>
        <AbsoluteFill style={{ justifyContent: "center" }}>
          <TitleCard title="How a video gets made" subtitle="Three steps, one TSX file" eyebrow="EXPLAINER" align="left" durationInFrames={TITLE_FRAMES} />
        </AbsoluteFill>
      </Sequence>
      <Sequence from={STEPS_FROM} durationInFrames={STEPS_FRAMES}>
        <AbsoluteFill style={{ justifyContent: "center", alignItems: "center", padding: 120 * unit }}>
          <Milestones items={STEPS} orientation={portrait ? "vertical" : "horizontal"} durationInFrames={STEPS_FRAMES} />
        </AbsoluteFill>
      </Sequence>
      <Sequence from={BROWSER_FROM} durationInFrames={BROWSER_FRAMES}>
        <AbsoluteFill style={{ justifyContent: "center", alignItems: "center" }}>
          <BrowserFrame url="app.example.com/checkout" style={{ width: width * 0.7, height: height * 0.5 }} durationInFrames={BROWSER_FRAMES}>
            <Checkout />
          </BrowserFrame>
          <Cursor
            path={[
              { frame: 0, x: width * 0.2, y: height * 0.85 },
              { frame: CLICK_FRAME - 6, x: width * 0.5 - 90, y: height * 0.645 },
            ]}
            clicks={[CLICK_FRAME]}
            durationInFrames={BROWSER_FRAMES}
          />
        </AbsoluteFill>
      </Sequence>
      <Sequence from={END_FROM} durationInFrames={END_FRAMES}>
        <AbsoluteFill>
          <EndScreen title="Render it again" subtitle="Change one line, get a new video" actions={["supermotion render"]} durationInFrames={END_FRAMES} />
        </AbsoluteFill>
      </Sequence>
      <ProgressBar position="bottom" height={6} />
      <Watermark text="supermotion.fyi" corner="top-right" />
    </AbsoluteFill>
  );
}

function Styled() {
  return (
    <ThemeProvider theme={STYLE}>
      <Video />
    </ThemeProvider>
  );
}

mount(() => (
  <Composition id="main" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} component={Styled} />
));
