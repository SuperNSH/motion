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
} from "nsh-motion";

const WIDTH = 1920;
const HEIGHT = 1080;
const FPS = 30;
const DURATION = 330;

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
    <AbsoluteFill style={{ backgroundColor: "#0b1220", backgroundImage: "linear-gradient(160deg, #0b1220 0%, #16213a 100%)" }}>
      <Sequence from={0} durationInFrames={90}>
        <AbsoluteFill style={{ justifyContent: "center" }}>
          <TitleCard title="Captions" subtitle="Timed words from an SRT file" eyebrow="CAPTIONS" durationInFrames={90} />
        </AbsoluteFill>
      </Sequence>
      <Sequence from={90} durationInFrames={240}>
        <Captions
          words={WORDS}
          maxWords={5}
          wordStyle={{ fontSize: 76 * unit, fontWeight: 700, color: "#f8fafc" }}
          activeStyle={{ color: "#38bdf8" }}
        />
      </Sequence>
      <ProgressBar position="bottom" height={6} />
      <Watermark text="nsh.dev" corner="top-right" />
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="main" width={WIDTH} height={HEIGHT} fps={FPS} durationInFrames={DURATION} component={Video} />
));
