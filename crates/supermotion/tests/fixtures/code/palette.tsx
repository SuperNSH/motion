import { mount } from "nsh";
import { AbsoluteFill, Code, Composition, codeThemes } from "supermotion";

const SOURCE = "const a = 1;\nconst b = 2;\nconst c = 3;";

type Props = { keyword: string };

function Scene(props: Props) {
  codeThemes.dark.keyword = props.keyword;
  return (
    <AbsoluteFill>
      <Code source={SOURCE} lang="ts" highlight="3" focus />
    </AbsoluteFill>
  );
}

mount(() => <Composition id="palette" width={640} height={200} fps={30} durationInFrames={1} component={Scene} />);
