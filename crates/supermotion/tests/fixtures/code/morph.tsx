import { mount } from "nsh";
import { AbsoluteFill, Code, CodeMorph, Composition } from "supermotion";

const FIRST = "const total = items.reduce((a, b) => a + b, 0);\nconst ok = true;";
const SECOND = "let sum = 0;\nlet ok = 1;";

type Props = { mode?: "code" | "morph"; at?: number; source?: string };

function Scene(props: Props) {
  return (
    <AbsoluteFill>
      {props.mode === "morph" ? <CodeMorph steps={[FIRST, SECOND]} lang="ts" at={props.at ?? 0} /> : <Code source={props.source ?? FIRST} lang="ts" />}
    </AbsoluteFill>
  );
}

mount(() => <Composition id="morph" width={640} height={200} fps={30} durationInFrames={60} component={Scene} />);
