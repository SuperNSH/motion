import { mount, Text } from "nsh";
import { AbsoluteFill, Composition, series, useCurrentFrame } from "supermotion";

function Intro() {
  const frame = useCurrentFrame();
  return <Text style={{ fontSize: 24, color: "#ffffff" }}>{`intro ${frame()}`}</Text>;
}

function Body() {
  const frame = useCurrentFrame();
  return <Text style={{ fontSize: 24, color: "#ffffff" }}>{`body ${frame()}`}</Text>;
}

function Outro() {
  const frame = useCurrentFrame();
  return <Text style={{ fontSize: 24, color: "#ffffff" }}>{`outro ${frame()}`}</Text>;
}

function Scene() {
  const problems = [
    () => series([{ durationInFrames: 0, component: Intro }]),
    () => series([{ durationInFrames: 2, offset: -1, component: Intro }]),
  ].map((run) => {
    try {
      run();
      return "accepted";
    } catch (error) {
      return (error as Error).message;
    }
  });
  return (
    <AbsoluteFill style={{ backgroundColor: "#000000" }}>
      <Text style={{ fontSize: 24, color: "#ffffff" }}>{problems.join("; ")}</Text>
      {series([
        { durationInFrames: 3, component: Intro },
        { durationInFrames: 2, offset: 1, component: Body },
        { durationInFrames: 2, component: Outro },
      ])}
    </AbsoluteFill>
  );
}

mount(() => <Composition id="series" width={320} height={180} fps={30} durationInFrames={10} component={Scene} />);
