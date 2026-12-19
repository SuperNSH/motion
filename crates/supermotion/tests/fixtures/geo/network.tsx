import { mount } from "nsh";
import { Composition, NetworkGraph } from "supermotion";

const ids = "abcdefghij".split("");
const links: [string, string][] = [["a", "b"], ["b", "c"], ["c", "d"], ["d", "e"], ["e", "a"], ["f", "g"], ["g", "h"], ["h", "i"], ["i", "j"], ["j", "f"]];

function Scene() {
  return (
    <NetworkGraph
      width={1280}
      height={720}
      progress={1}
      nodes={ids.map((id) => ({ id, label: "Service " + id }))}
      edges={links.map(([from, to]) => ({ from, to }))}
    />
  );
}

mount(() => <Composition id="network" width={1280} height={720} fps={30} durationInFrames={60} component={Scene} />);
