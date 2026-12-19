import { mount, Text } from "nsh";
import { AbsoluteFill, Captions, Composition, type CaptionsProps } from "supermotion";

const WORDS = [
  { text: "ONE", startMs: 0, endMs: 1000 },
  { text: "TWO", startMs: 1000, endMs: 2000 },
];

function Stage(props: Omit<CaptionsProps, "words"> & { words?: CaptionsProps["words"] }) {
  return (
    <AbsoluteFill style={{ backgroundColor: "#1e293b" }}>
      <Captions {...props} words={props.words ?? WORDS} />
    </AbsoluteFill>
  );
}

const CJK_SENTENCE = "我们今天来聊一聊人工智能如何改变日常生活和工作的方式，这会影响每一个人。";
const CJK = Array.from(CJK_SENTENCE).map((text, index) => ({ text, startMs: index * 100, endMs: index * 100 + 100 }));

const size = { width: 640, height: 360, fps: 30, durationInFrames: 60 };

mount(() => [
  <Composition id="karaoke" {...size} component={() => <Stage mode="karaoke" />} />,
  <Composition id="pill" {...size} component={() => <Stage mode="pill" preset="news" />} />,
  <Composition id="cjk-page" {...size} component={() => <Stage words={CJK} />} />,
  <Composition id="cjk-pill" {...size} component={() => <Stage words={CJK} mode="pill" preset="news" />} />,
  <Composition id="word" {...size} component={() => <Stage mode="word" />} />,
  <Composition id="reveal" {...size} component={() => <Stage mode="reveal" />} />,
  <Composition id="top" {...size} component={() => <Stage placement="top" />} />,
  <Composition id="page-default" {...size} component={() => <Stage />} />,
  <Composition id="page-explicit" {...size} component={() => <Stage mode="page" preset="bold" />} />,
  <Composition id="upcoming" {...size} component={() => <Stage upcomingStyle={{ color: "#ff0000" }} />} />,
  <Composition
    id="glass"
    {...size}
    component={() => (
      <AbsoluteFill style={{ backgroundColor: "#f3ede2" }}>
        <Captions words={WORDS} preset="glass" />
      </AbsoluteFill>
    )}
  />,
  <Composition
    id="metadata"
    {...size}
    component={() => (
      <Stage
        words={[{ text: "ONE", startMs: 0, endMs: 1000, speaker: "A", metadata: { tag: "x" } }, { text: "TWO", startMs: 1000, endMs: 2000 }]}
        renderWord={(word, state) => (
          <Text style={{ color: "#ffffff", fontSize: 21 }}>{`${word.text}:${state.speaker ?? "-"}:${String((state.metadata as { tag?: string } | undefined)?.tag ?? "-")}:${Math.round(state.elapsedMs())}`}</Text>
        )}
      />
    )}
  />,
  <Composition
    id="custom"
    {...size}
    component={() => (
      <Stage renderWord={(word) => <Text style={{ color: "#ffffff", fontSize: 21 }}>{`<${word.text}>`}</Text>} />
    )}
  />,
]);
