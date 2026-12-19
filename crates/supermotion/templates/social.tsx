import { mount } from "nsh";
import {
  AbsoluteFill,
  Badge,
  Chat,
  Composition,
  EndScreen,
  Notification,
  ProgressBar,
  SafeArea,
  Sequence,
  SocialPost,
  Testimonial,
  TitleCard,
  Watermark,
  useVideoConfig,
  stylePresets,
  ThemeProvider,
  type StyleId,
} from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 420;

const STYLE: StyleId = "tactile-candy";
const S = stylePresets[STYLE];

function Video() {
  const { width, height } = useVideoConfig();
  const unit = Math.min(width, height) / 1080;
  const format = height > width ? "reels" : height === width ? "square" : "landscape";
  return (
    <AbsoluteFill style={{ backgroundColor: S.palette.ground, backgroundImage: `linear-gradient(160deg, ${S.palette.ground} 0%, ${S.palette.groundAlt} 100%)` }}>
      <SafeArea format={format}>
        <Sequence from={0} durationInFrames={90}>
          <AbsoluteFill style={{ justifyContent: "center", alignItems: "center" }}>
            <TitleCard title="New block drop" subtitle="Lower thirds, cards and frames" eyebrow="THIS WEEK" align="center" durationInFrames={90} />
          </AbsoluteFill>
        </Sequence>
        <Sequence from={90} durationInFrames={120}>
          <AbsoluteFill style={{ justifyContent: "center", alignItems: "center", gap: 36 * unit }}>
            <Badge label="NEW" tone="accent" durationInFrames={120} />
            <SocialPost
              name="Ada Lovelace"
              handle="@ada"
              body="The block library is out: lower thirds, cards and frames, all from TSX."
              likes={1284}
              time="2h"
              durationInFrames={120}
            />
          </AbsoluteFill>
        </Sequence>
        <Sequence from={210} durationInFrames={90}>
          <AbsoluteFill style={{ justifyContent: "center", alignItems: "center", gap: 36 * unit }}>
            <Chat
              messages={[
                { from: "them", text: "Can we add a lower third?" },
                { from: "me", text: "Already in the block library." },
              ]}
              durationInFrames={90}
            />
            <Notification title="Render finished" body="out.mp4 is ready" app="Motion" durationInFrames={90} />
          </AbsoluteFill>
        </Sequence>
        <Sequence from={300} durationInFrames={60}>
          <AbsoluteFill style={{ justifyContent: "center", alignItems: "center", gap: 36 * unit }}>
            <Testimonial quote="We cut our review loop in half." name="Grace Hopper" role="Head of Video" rating={5} durationInFrames={60} />
          </AbsoluteFill>
        </Sequence>
        <Sequence from={360} durationInFrames={60}>
          <AbsoluteFill style={{ justifyContent: "center", alignItems: "center" }}>
            <EndScreen title="Follow for more" subtitle="New motion blocks every week" actions={["Follow"]} durationInFrames={60} />
          </AbsoluteFill>
        </Sequence>
      </SafeArea>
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
