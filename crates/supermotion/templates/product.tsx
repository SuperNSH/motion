import { mount, Text, View } from "nsh";
import {
  AbsoluteFill,
  Composition,
  Cursor,
  EndScreen,
  LaptopFrame,
  LogoReveal,
  PhoneFrame,
  ProgressBar,
  QuoteCard,
  Sequence,
  Watermark,
  useVideoConfig,
  stylePresets,
  ThemeProvider,
  type StyleId,
} from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 390;

const STYLE: StyleId = "signal-magazine";
const S = stylePresets[STYLE];

function Video() {
  const { width, height } = useVideoConfig();
  const portrait = height > width;
  const unit = Math.min(width, height) / 1080;
  const deviceWidth = portrait ? width * 0.8 : width * 0.7;
  const deviceHeight = portrait ? height * 0.66 : height * 0.56;
  const screen = (
    <AbsoluteFill style={{ justifyContent: "center", alignItems: "center", backgroundColor: S.palette.surface, gap: 32 * unit }}>
      <View style={{ width: 360 * unit, height: 96 * unit, borderRadius: 48 * unit, backgroundColor: S.palette.accent, alignItems: "center", justifyContent: "center" }}>
        <Text style={{ color: S.palette.accentInk, fontSize: 34 * unit, fontWeight: 700 }}>Pay now</Text>
      </View>
    </AbsoluteFill>
  );
  return (
    <AbsoluteFill style={{ backgroundColor: S.palette.ground, backgroundImage: `linear-gradient(135deg, ${S.palette.groundAlt} 0%, ${S.palette.ground} 100%)` }}>
      <Sequence from={0} durationInFrames={90}>
        <AbsoluteFill style={{ justifyContent: "center", alignItems: "center" }}>
          <LogoReveal name="Native Shell" tagline="Motion, from TSX" durationInFrames={90} />
        </AbsoluteFill>
      </Sequence>
      <Sequence from={90} durationInFrames={150}>
        <AbsoluteFill style={{ justifyContent: "center", alignItems: "center" }}>
          {portrait ? (
            <PhoneFrame style={{ width: deviceWidth, height: deviceHeight }} durationInFrames={150}>
              {screen}
            </PhoneFrame>
          ) : (
            <LaptopFrame style={{ width: deviceWidth, height: deviceHeight }} durationInFrames={150}>
              {screen}
            </LaptopFrame>
          )}
          <Cursor
            path={[
              { frame: 0, x: width * 0.25, y: height * 0.8 },
              { frame: 30, x: width * 0.5, y: height * 0.56 },
            ]}
            clicks={[40]}
            durationInFrames={150}
          />
        </AbsoluteFill>
      </Sequence>
      <Sequence from={240} durationInFrames={90}>
        <AbsoluteFill style={{ justifyContent: "center", alignItems: "center" }}>
          <QuoteCard quote="Motion that ships with the product." author="Ada Lovelace" role="Product lead" durationInFrames={90} />
        </AbsoluteFill>
      </Sequence>
      <Sequence from={330} durationInFrames={60}>
        <AbsoluteFill>
          <EndScreen title="Try it today" subtitle="supermotion.fyi" actions={["Get started"]} durationInFrames={60} />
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
