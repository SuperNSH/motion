import { mount, type JSX } from "nsh";
import { AbsoluteFill, Code, CodeMorph, CodeTyping, CodeWindow, Composition, Terminal, useCurrentFrame } from "supermotion";

const FIRST = "const total = items.reduce((a, b) => a + b, 0);\nconst ok = true;\nreturn total;";
const SECOND = "let sum = 0;\nlet ok = 1;";

type Props = { kind?: "code" | "activeLine" | "window" | "morph" | "typing" | "terminal"; late?: boolean };

function Scene(props: Props) {
  const frame = useCurrentFrame();
  const late = () => props.late ?? frame() >= 1;
  const body = (): JSX.Element => {
    switch (props.kind ?? "code") {
      case "activeLine":
        return <Code source={FIRST} lang="ts" theme="dark" activeLine={late() ? 3 : 1} activeLineSpan={1} accentColor="#e83e6b" />;
      case "window":
        return (
          <CodeWindow title={late() ? "after.ts" : "before.ts"} theme={late() ? "light" : "dark"}>
            <Code source={FIRST} lang="ts" theme={late() ? "light" : "dark"} />
          </CodeWindow>
        );
      case "morph":
        return <CodeMorph steps={late() ? [SECOND, FIRST] : [FIRST, SECOND]} lang="ts" at={0} theme={late() ? "light" : "dark"} />;
      case "typing":
        return <CodeTyping source={late() ? SECOND : FIRST} lang="ts" cps={300} theme={late() ? "light" : "dark"} />;
      case "terminal":
        return (
          <Terminal
            lines={late() ? [{ command: "ls", output: ["after"] }] : [{ command: "npm test", output: ["before"] }]}
            prompt={late() ? ">" : "$"}
            theme={late() ? "light" : "dark"}
          />
        );
      default:
        return (
          <Code
            source={late() ? SECOND : FIRST}
            lang={late() ? "plain" : "ts"}
            highlight={late() ? "2" : "1"}
            focus={late()}
            lineNumbers={late()}
            theme={late() ? "light" : "dark"}
          />
        );
    }
  };
  const listing = body();
  return <AbsoluteFill>{listing}</AbsoluteFill>;
}

mount(() => <Composition id="reactive" width={640} height={300} fps={30} durationInFrames={4} component={Scene} />);
