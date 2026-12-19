import { mount } from "nsh";
import { Composition } from "supermotion";
import { Greeting } from "test/native";

function Scene() {
  return <Greeting label="from the crate" />;
}

mount(() => <Composition id="native" width={320} height={180} fps={30} durationInFrames={10} component={Scene} />);
