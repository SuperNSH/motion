import { mount } from "nsh";
import { Composition, MapPin, WorldMap } from "supermotion";

function Scene() {
  return (
    <WorldMap width={960} height={540} projection="equirectangular" draw={1}>
      <MapPin at={[0, 0]} color="#00ff00" size={16} delay={10} />
    </WorldMap>
  );
}

mount(() => <Composition id="pin" width={960} height={540} fps={30} durationInFrames={60} component={Scene} />);
