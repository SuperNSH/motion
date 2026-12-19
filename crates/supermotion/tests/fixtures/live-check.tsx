import { mount, Text } from "nsh";
import { AbsoluteFill, Composition } from "supermotion";
import "../../../../tsx/player.tsx";
import { isLive, isPreview } from "../../../../tsx/host.ts";

// Importing the player makes the app live, but it is not the preview window.
const failures: string[] = [];
if (!isLive()) failures.push("the player did not make the app live");
if (isPreview()) failures.push("the player made the app a preview");

function Scene() {
  return (
    <AbsoluteFill>
      <Text>{failures.length === 0 ? "ok" : failures.join("\n")}</Text>
    </AbsoluteFill>
  );
}

mount(() => <Composition id="live-check" width={320} height={180} fps={30} durationInFrames={2} component={Scene} />);
