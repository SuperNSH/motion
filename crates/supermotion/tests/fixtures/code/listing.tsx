import { mount } from "nsh";
import { AbsoluteFill, Code, Composition, type CodeTheme } from "supermotion";

const SOURCE = "import { ready } from \"./lib\";\n\nconst count = 42;\nfunction greet(name: string) {\n  return `hi ${name}`;\n}\n// done\n// the widest line keeps the listing wider than the sampled columns in these tests\n";

type Props = {
  source?: string;
  lang?: string;
  theme?: CodeTheme;
  highlight?: string;
  activeLine?: number;
  activeLineSpan?: number;
  accentColor?: string;
  focus?: boolean;
  lineNumbers?: boolean;
  diff?: boolean;
};

function Scene(props: Props) {
  return (
    <AbsoluteFill>
      <Code
        source={props.source ?? SOURCE}
        lang={props.lang ?? "ts"}
        theme={props.theme ?? "dark"}
        highlight={props.highlight}
        activeLine={props.activeLine}
        activeLineSpan={props.activeLineSpan}
        accentColor={props.accentColor}
        focus={props.focus ?? false}
        lineNumbers={props.lineNumbers ?? false}
        diff={props.diff ?? false}
      />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="listing" width={640} height={360} fps={30} durationInFrames={2} component={Scene} />);
