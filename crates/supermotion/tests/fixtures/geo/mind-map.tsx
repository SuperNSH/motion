import { mount } from "nsh";
import { Composition, MindMap } from "supermotion";

const branches = Array.from({ length: 8 }, (_, index) => ({
  label: "Initiative " + index + " with a long name",
  children: Array.from({ length: index % 4 }, (_, leaf) => ({ label: "b" + index + " leaf with long label " + leaf })),
}));

function Scene() {
  return <MindMap width={1280} height={720} progress={1} root={{ label: "Roadmap for the year", children: branches }} />;
}

mount(() => <Composition id="mind-map" width={1280} height={720} fps={30} durationInFrames={60} component={Scene} />);
