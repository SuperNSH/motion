import { mount, Text, token } from "nsh";
import { t } from "nsh/i18n";
import { AbsoluteFill, Composition } from "supermotion";
import { Hello } from "@lib";

function Scene() {
  return (
    <AbsoluteFill>
      <Text>app entry</Text>
      <Hello />
      <Text>{`${t("greeting")} ${token("primary")}`}</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="app" width={320} height={180} fps={30} durationInFrames={10} component={Scene} />);
