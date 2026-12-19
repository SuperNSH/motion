import { mount } from "nsh";
import { AbsoluteFill, Captions, Composition, Sequence } from "supermotion";

const WORDS = [
  { text: "ONE", startMs: 0, endMs: 1000 },
  { text: "TWO", startMs: 1000, endMs: 2000 },
];

const PAGED = [
  { text: "one", startMs: 0, endMs: 250 },
  { text: "two", startMs: 250, endMs: 500 },
  { text: "three", startMs: 500, endMs: 750 },
  { text: "four", startMs: 750, endMs: 1000 },
  { text: "five", startMs: 2000, endMs: 2500 },
  { text: "six", startMs: 2500, endMs: 3000 },
];

const SEQUENCED = [{ text: "seq", startMs: 0, endMs: 1000 }];

function Red() {
  return (
    <AbsoluteFill>
      <Captions words={WORDS} activeStyle={{ color: "#ff0000" }} />
    </AbsoluteFill>
  );
}

function Default() {
  return (
    <AbsoluteFill>
      <Captions words={WORDS} />
    </AbsoluteFill>
  );
}

function Paged() {
  return (
    <AbsoluteFill>
      <Captions words={PAGED} />
    </AbsoluteFill>
  );
}

function Sequenced() {
  return (
    <AbsoluteFill>
      <Sequence from={30} durationInFrames={60}>
        <Captions words={SEQUENCED} />
      </Sequence>
    </AbsoluteFill>
  );
}

mount(() => [
  <Composition id="captions" width={640} height={360} fps={30} durationInFrames={60} component={Red} />,
  <Composition id="captions-default" width={640} height={360} fps={30} durationInFrames={60} component={Default} />,
  <Composition id="pages" width={640} height={360} fps={30} durationInFrames={120} component={Paged} />,
  <Composition id="sequence" width={640} height={360} fps={30} durationInFrames={90} component={Sequenced} />,
]);
