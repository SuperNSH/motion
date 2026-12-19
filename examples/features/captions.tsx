import { mount, Text, View, type JSX } from "nsh";
import { AbsoluteFill, Captions, Composition, Sequence, captionsFromElevenLabs, parseSrt, type CaptionWord } from "supermotion";

const SCENE_FRAMES = 42;
const STEP_MS = 330;

function timed(text: string, startMs: number): CaptionWord[] {
  return text.split(" ").map((word, index) => ({
    text: word,
    startMs: startMs + index * STEP_MS,
    endMs: startMs + (index + 1) * STEP_MS - 40,
  }));
}

const ENGLISH = "Every word lights up in sync";
const CHINESE = parseSrt("1\n00:00:00,000 --> 00:00:03,000\n你好，世界。「日本語」です");
const SPOKEN = captionsFromElevenLabs({
  words: [
    { text: "Spoken", start: 0, end: 0.33, type: "word" },
    { text: " ", start: 0.33, end: 0.36, type: "spacing" },
    { text: "words", start: 0.36, end: 0.7, type: "word" },
    { text: " ", start: 0.7, end: 0.72, type: "spacing" },
    { text: "from", start: 0.72, end: 1.0, type: "word" },
    { text: "a", start: 1.0, end: 1.1, type: "word" },
    { text: "transcript", start: 1.1, end: 1.4, type: "word" },
  ],
});

type SceneProps = {
  label: string;
  words: CaptionWord[];
  mode?: "page" | "word" | "highlight" | "karaoke" | "reveal" | "pop" | "pill";
  preset?: "bold" | "clean" | "news" | "neon" | "tiktok";
  placement?: "top" | "center" | "bottom";
  safeArea?: boolean;
  maxLines?: number;
  spokenStyle?: { color: string };
  upcomingStyle?: { color: string };
  renderWord?: (word: CaptionWord, state: { active: () => boolean }) => JSX.Element;
};

function Scene(props: SceneProps) {
  return (
    <AbsoluteFill style={{ backgroundColor: "#0f172a" }}>
      <View style={{ position: "absolute", left: 120, top: 80, flexDirection: "row" }}>
        <Text style={{ color: "#93c5fd", fontSize: 34, fontWeight: "bold" }}>{props.label}</Text>
      </View>
      <Captions
        words={props.words}
        mode={props.mode}
        preset={props.preset}
        placement={props.placement}
        safeArea={props.safeArea}
        maxLines={props.maxLines}
        spokenStyle={props.spokenStyle}
        upcomingStyle={props.upcomingStyle}
        renderWord={props.renderWord}
      />
    </AbsoluteFill>
  );
}

const SCENES: SceneProps[] = [
  { label: "page · bold", words: timed(ENGLISH, 0) },
  { label: "word · bold", words: timed(ENGLISH, 0), mode: "word" },
  { label: "highlight · clean", words: timed(ENGLISH, 0), mode: "highlight", preset: "clean" },
  { label: "karaoke · neon", words: timed(ENGLISH, 0), mode: "karaoke", preset: "neon" },
  { label: "reveal · news", words: timed(ENGLISH, 0), mode: "reveal", preset: "news" },
  { label: "pop · tiktok", words: timed(ENGLISH, 0), mode: "pop", preset: "tiktok" },
  { label: "pill · top", words: timed(ENGLISH, 0), mode: "pill", placement: "top" },
  { label: "chinese and japanese · clean", words: CHINESE, preset: "clean", placement: "center" },
  {
    label: "spokenStyle and upcomingStyle",
    words: SPOKEN,
    spokenStyle: { color: "#38bdf8" },
    upcomingStyle: { color: "#64748b" },
  },
  {
    label: "renderWord · maxLines 1, no safe area",
    words: timed(ENGLISH, 0),
    maxLines: 1,
    safeArea: false,
    renderWord: (word, state) => (
      <Text style={{ color: state.active() ? "#f0abfc" : "#e2e8f0", fontSize: 60, fontWeight: "bold" }}>{word.text}</Text>
    ),
  },
];

function Reel() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#0f172a" }}>
      {SCENES.map((scene, index) => (
        <Sequence from={index * SCENE_FRAMES} durationInFrames={SCENE_FRAMES}>
          <Scene {...scene} />
        </Sequence>
      ))}
    </AbsoluteFill>
  );
}

mount(() => [
  <Composition id="captions" width={1920} height={1080} fps={30} durationInFrames={SCENES.length * SCENE_FRAMES} component={Reel} />,
]);
