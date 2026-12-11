import { mount } from "nsh";
import {
  AbsoluteFill,
  BrowserFrame,
  Composition,
  Cursor,
  EndScreen,
  ProgressBar,
  Sequence,
  Milestones,
  TitleCard,
  Watermark,
  useVideoConfig,
} from "nsh-motion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 420;

const STEPS = [
  { label: "Write", detail: "Describe the scene in TSX", time: "Step 1" },
  { label: "Render", detail: "Each frame is a pure function of its number", time: "Step 2" },
  { label: "Encode", detail: "Pixels become an MP4 on your machine", time: "Step 3" },
];

function Video() {
  const { width, height } = useVideoConfig();
  const portrait = height > width;
  const unit = Math.min(width, height) / 1080;
  return (
    <AbsoluteFill style={{ backgroundColor: "#0b1220" }}>
      <Sequence from={0} durationInFrames={90}>
        <AbsoluteFill style={{ justifyContent: "center" }}>
          <TitleCard title="How a video gets made" subtitle="Three steps, one TSX file" eyebrow="EXPLAINER" align="left" durationInFrames={90} />
        </AbsoluteFill>
      </Sequence>
      <Sequence from={90} durationInFrames={120}>
        <AbsoluteFill style={{ justifyContent: "center", alignItems: "center", padding: 120 * unit }}>
          <Milestones items={STEPS} orientation={portrait ? "vertical" : "horizontal"} durationInFrames={120} />
        </AbsoluteFill>
      </Sequence>
      <Sequence from={210} durationInFrames={120}>
        <AbsoluteFill style={{ justifyContent: "center", alignItems: "center" }}>
          <BrowserFrame url="app.example.com/checkout" style={{ width: width * 0.7, height: height * 0.5 }} durationInFrames={120}>
            <AbsoluteFill style={{ justifyContent: "center", alignItems: "center", backgroundColor: "#111c31" }} />
          </BrowserFrame>
          <Cursor
            path={[
              { frame: 0, x: width * 0.2, y: height * 0.85 },
              { frame: 24, x: width * 0.5, y: height * 0.62 },
            ]}
            clicks={[30]}
            durationInFrames={120}
          />
        </AbsoluteFill>
      </Sequence>
      <Sequence from={330} durationInFrames={90}>
        <AbsoluteFill>
          <EndScreen title="Render it again" subtitle="Change one line, get a new video" actions={["nsh-motion render"]} durationInFrames={90} />
        </AbsoluteFill>
      </Sequence>
      <ProgressBar position="bottom" height={6} />
      <Watermark text="nsh.dev" corner="top-right" />
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="main" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} component={Video} />
));
