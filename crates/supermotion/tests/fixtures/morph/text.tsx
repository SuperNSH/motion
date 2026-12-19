import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, CountFlip, Ticker, TextMorph } from "supermotion";

function Plain() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Text style={{ color: "#ffffff", fontSize: 48, fontWeight: 700 }}>Morph</Text>
    </AbsoluteFill>
  );
}

function Settled() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <TextMorph texts={["Morph"]} at={[0]} durationInFrames={20} fontSize={48} fontWeight={700} color="#ffffff" />
    </AbsoluteFill>
  );
}

function Changing() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <TextMorph
        texts={["Native", "Morph"]}
        at={[0, 20]}
        durationInFrames={20}
        fontSize={48}
        fontWeight={700}
        color="#ffffff"
      />
    </AbsoluteFill>
  );
}

function PlainThere() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Text style={{ color: "#ffffff", fontSize: 48, fontWeight: 700 }}>Hello there</Text>
    </AbsoluteFill>
  );
}

function WordThere() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <TextMorph
        texts={["Hello world", "Hello there"]}
        at={[0, 20]}
        durationInFrames={20}
        match="word"
        fontSize={48}
        fontWeight={700}
        color="#ffffff"
      />
    </AbsoluteFill>
  );
}

function Count(props: { from: number }) {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <CountFlip from={props.from} to={1234} at={0} durationInFrames={20} fontSize={60} />
    </AbsoluteFill>
  );
}

function CountUp() {
  return <Count from={0} />;
}

function CountStatic() {
  return <Count from={1234} />;
}

function NamedColor() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <TextMorph texts={["Morph"]} at={[0]} durationInFrames={20} fontSize={48} fontWeight={700} color="white" />
    </AbsoluteFill>
  );
}

function CountNegative() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <CountFlip from={-5} to={-120} at={0} durationInFrames={20} fontSize={60} />
    </AbsoluteFill>
  );
}

const LOWER = Array.from({ length: 120 }, (_, i) => "abcdefghijklmnopqrstuvwxyz0123456789"[i % 36]).join("");
const UPPER = Array.from({ length: 120 }, (_, i) => "ABCDEFGHIJKLMNOPQRSTUVWXYZ"[i % 26]).join("");

function LongText() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <TextMorph
        texts={[LOWER, UPPER]}
        at={[0, 20]}
        fontSize={14}
        fontWeight={700}
        color="#ffffff"
      />
    </AbsoluteFill>
  );
}

function TickerScene() {
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Ticker words={["one", "two"]} hold={10} slide={10} fontSize={60} fontWeight={700} color="#ffffff" />
    </AbsoluteFill>
  );
}

mount(() => (
  <>
    <Composition id="plain" width={320} height={180} fps={30} durationInFrames={120} component={Plain} />
    <Composition id="text-settled" width={320} height={180} fps={30} durationInFrames={120} component={Settled} />
    <Composition id="text-changing" width={320} height={180} fps={30} durationInFrames={120} component={Changing} />
    <Composition id="plain-there" width={320} height={180} fps={30} durationInFrames={120} component={PlainThere} />
    <Composition id="word-there" width={320} height={180} fps={30} durationInFrames={120} component={WordThere} />
    <Composition id="count-up" width={320} height={180} fps={30} durationInFrames={120} component={CountUp} />
    <Composition id="count-static" width={320} height={180} fps={30} durationInFrames={120} component={CountStatic} />
    <Composition id="ticker" width={320} height={180} fps={30} durationInFrames={120} component={TickerScene} />
    <Composition id="text-named-color" width={320} height={180} fps={30} durationInFrames={120} component={NamedColor} />
    <Composition
      id="count-negative"
      width={320}
      height={180}
      fps={30}
      durationInFrames={120}
      component={CountNegative}
    />
    <Composition
      id="text-long"
      width={1920}
      height={1080}
      fps={30}
      durationInFrames={120}
      component={LongText}
    />
  </>
));
