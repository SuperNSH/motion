import { mount } from "nsh";
import { Composition, MapZoom, WorldMap } from "supermotion";

function Scene() {
  return (
    <MapZoom to="FR" at={0} durationInFrames={60}>
      <WorldMap width={960} height={540} projection="equirectangular" highlight={{ FR: "#ff0000" }} draw={1} />
    </MapZoom>
  );
}

mount(() => <Composition id="zoom" width={960} height={540} fps={30} durationInFrames={90} component={Scene} />);
