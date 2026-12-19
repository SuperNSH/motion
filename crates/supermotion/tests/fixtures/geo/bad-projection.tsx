import { mount } from "nsh";
import { Composition, WorldMap } from "supermotion";

function Scene() {
  return <WorldMap width={960} height={540} projection={"cylinder" as "robinson"} />;
}

mount(() => <Composition id="bad" width={960} height={540} fps={30} durationInFrames={30} component={Scene} />);
