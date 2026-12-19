import { mount } from "nsh";
import { Composition, MapPin, WorldMap } from "supermotion";

function Scene() {
  return (
    <WorldMap width={320} height={180} projection="robinson">
      <MapPin at={[2, 48]} label="Paris" progress={1} />
    </WorldMap>
  );
}

mount(() => <Composition id="pin-top" width={320} height={180} fps={30} durationInFrames={60} component={Scene} />);
