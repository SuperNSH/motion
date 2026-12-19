import { mount } from "nsh";
import { Composition, WorldMap } from "supermotion";

function Scene() {
  return <WorldMap width={960} height={540} projection="equirectangular" center={[150, 0]} highlight={{ RU: "#00ff00" }} draw={1} />;
}

mount(() => <Composition id="seam" width={960} height={540} fps={30} durationInFrames={60} component={Scene} />);
