import { mount, Text } from "nsh";
import { AbsoluteFill, Captions, Composition, parseSrt } from "supermotion";

const SRT = `1
00:00:00,400 --> 00:00:03,000
Captions light up one word at a time,
keeping pace with the speech.

2
00:00:03,200 --> 00:00:06,000
Each page holds a few words.
A pause starts the next page.
`;

const WORDS = parseSrt(SRT);

function Scene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#0f172a", alignItems: "center", justifyContent: "center" }}>
      <Text style={{ color: "#64748b", fontSize: 28 }}>Native Shell captions</Text>
      <Captions words={WORDS} />
    </AbsoluteFill>
  );
}

mount(() => (
  <Composition id="main" width={1280} height={720} fps={30} durationInFrames={180} component={Scene} />
));
