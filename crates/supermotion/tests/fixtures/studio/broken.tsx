import { mount, Text } from "nsh";
import { Composition } from "supermotion";

function Card() {
  const label: string | null = null;
  if (label === null) throw new Error("the card has no label");
  return <Text>{label}</Text>;
}

mount(() => <Composition id="broken" width={320} height={180} fps={30} durationInFrames={30} component={Card} />);
