import { mount } from "nsh";
import { Composition, WorldMap } from "nsh-motion";

function Scene() {
  return <WorldMap width={960} height={540} projection="mercator" highlight={{ RU: "#00ff00" }} draw={1} />;
}

mount(() => <Composition id="mercator" width={960} height={540} fps={30} durationInFrames={60} component={Scene} />);
