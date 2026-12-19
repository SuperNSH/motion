import { mount } from "nsh";
import {
  AbsoluteFill,
  Captions,
  Composition,
  ProgressBar,
  Sequence,
  TitleCard,
  Watermark,
  parseSrt,
  useVideoConfig,
  stylePresets,
  ThemeProvider,
  type StyleId,
} from "supermotion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 330;

const STYLE: StyleId = "signal-magazine";
const S = stylePresets[STYLE];

const SCRIPT = `1
00:00:00,400 --> 00:00:02,600
Captions are timed words,

2
00:00:02,700 --> 00:00:04,900
so every line lands on its beat.

3
00:00:05,000 --> 00:00:07,400
Edit the script, then render again.

4
00:00:07,500 --> 00:00:10,400
The timing comes straight from the file.
`;

const WORDS = parseSrt(SCRIPT);

function Video() {
  const { width, height } = useVideoConfig();
  const unit = Math.min(width, height) / 1080;
  return (
    <AbsoluteFill style={{ backgroundColor: S.palette.ground, backgroundImage: `linear-gradient(160deg, ${S.palette.ground} 0%, ${S.palette.groundAlt} 100%)` }}>
      <Sequence from={0} durationInFrames={90}>
        <AbsoluteFill style={{ justifyContent: "center" }}>
          <TitleCard title="Captions" subtitle="Timed words from an SRT file" eyebrow="CAPTIONS" durationInFrames={90} />
        </AbsoluteFill>
      </Sequence>
      <Sequence from={90} durationInFrames={240}>
        <Captions
          words={WORDS}
          mode="page"
          maxWords={5}
          wordStyle={{ fontSize: 76 * unit, fontWeight: 700, color: S.palette.ink }}
          activeStyle={{ color: S.palette.accent }}
          upcomingStyle={{ color: S.palette.ink }}
        />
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
